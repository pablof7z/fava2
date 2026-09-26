//! NIP-42 AUTH: answering a relay's challenge through the app's policy and
//! signer, and what waits for the answer: REQs, counts and sends refused with
//! `auth-required:`.

use std::sync::Arc;

use nostr::prelude::{Event, EventId, PublicKey};

use super::{Auth, Conn, ConnState, Sent, Shared, State, count_id, sub_id};
use crate::context::{AuthenticationChallenge, AuthenticationDecision, auth_builder};
use crate::wire::OutboundFrame;

pub(super) fn auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
}

pub(super) enum Waiting {
    Subscription(u64, String),
    Count(u64),
    Send(u64),
}

impl Shared {
    pub(super) async fn authenticate(
        &self,
        attempt: u64,
        challenge: String,
        required: Option<PublicKey>,
    ) -> Result<Event, String> {
        let request = AuthenticationChallenge {
            relay: self.url.clone(),
            text: challenge.clone(),
            attempt,
            required_account: required,
        };
        let Some(authentication) = self
            .authentication
            .lock()
            .expect("relay authentication poisoned")
            .clone()
        else {
            return Err("fava shut down".into());
        };
        let AuthenticationDecision::Authenticate { account } =
            authentication.policy.decide(request).await
        else {
            return Err("authentication declined".into());
        };
        if required.is_some_and(|required| required != account) {
            return Err("chosen account is not the event's author".into());
        }
        let builder = auth_builder(&self.url, &challenge)?;
        let event = authentication.signer.sign(account, builder).await?;
        Ok(event)
    }

    /// The challenge to answer and as whom. A relay's challenge is answered
    /// when the policy agrees, even before anything is refused: some relays
    /// quietly leave events out for unauthenticated connections. The main
    /// connection answers as its required account when it has one; otherwise
    /// a pending sender supplies ordinary send-only AUTH. REQs and counts
    /// matter only when neither supplies an identity, and the policy is asked
    /// only once per connection.
    pub(super) fn auth_wanted(&self, conn: Conn) -> Option<(String, Option<PublicKey>)> {
        let mut state = self.lock();
        let sender = state
            .sends
            .values()
            .filter(|send| {
                send.conn == conn && !state.declined_authors.contains(&send.event.pubkey)
            })
            .min_by_key(|send| send.awaiting_auth.is_none())
            .map(|send| send.event.pubkey);
        // Without a required account or send to authenticate for, Main asks
        // only if it has REQs or counts whose answers could depend on it.
        let reads = !state.subscriptions.is_empty() || !state.counts.is_empty();
        let current = state.conns.get_mut(&conn)?;
        if !matches!(current.auth, Auth::None) {
            return None;
        }
        let required = match conn {
            Conn::Main => self.required_account.or(sender),
            Conn::Author(author) => Some(author),
        };
        if required.is_none() && (current.declined || !reads) {
            return None;
        }
        let challenge = current.challenge.clone()?;
        current.auth = Auth::Running;
        current.required = required;
        Some((challenge, required))
    }

    pub(super) fn auth_result(&self, conn: Conn, result: Result<Event, String>) {
        let mut state = self.lock();
        let Some(current) = state.conns.get_mut(&conn) else {
            return;
        };
        match result {
            Ok(event) => {
                current.auth = Auth::Sent(event.id, event.pubkey);
                current.outbound.push_front(OutboundFrame::Auth { event });
                current.wake.notify_one();
            }
            // Declined or unsigned: what waited ends with the relay's own
            // `auth-required:` message. Declining to pick an account leaves
            // the connection open to AUTH as a send's author later.
            Err(_) => {
                let waiting = match current.required {
                    None => {
                        current.auth = Auth::None;
                        current.declined = true;
                        Self::take_waiting(&mut state, conn)
                    }
                    Some(author) if conn == Conn::Main && self.required_account == Some(author) => {
                        current.auth = Auth::Failed;
                        current.required = None;
                        Self::take_waiting(&mut state, conn)
                    }
                    Some(author) => {
                        // Only this author's sends end: the main connection
                        // can still authenticate for reads or another author,
                        // so REQs and counts keep waiting for that.
                        current.auth = match conn {
                            Conn::Main => Auth::None,
                            Conn::Author(_) => Auth::Failed,
                        };
                        current.required = None;
                        state.declined_authors.insert(author);
                        state
                            .sends
                            .iter()
                            .filter(|(_, send)| {
                                send.conn == conn
                                    && send.event.pubkey == author
                                    && send.awaiting_auth.is_some()
                            })
                            .map(|(id, _)| Waiting::Send(*id))
                            .collect()
                    }
                };
                if let Some(current) = state.conns.get(&conn) {
                    current.wake.notify_one();
                }
                drop(state);
                self.fail_waiting(waiting, None);
            }
        }
    }

    fn take_waiting(state: &mut State, conn: Conn) -> Vec<Waiting> {
        let mut waiting = Vec::new();
        if conn == Conn::Main {
            for (id, subscription) in &mut state.subscriptions {
                if let Some(message) = subscription.awaiting_auth.take() {
                    waiting.push(Waiting::Subscription(*id, message));
                }
            }
            for (id, count) in &state.counts {
                if count.awaiting_auth.is_some() {
                    waiting.push(Waiting::Count(*id));
                }
            }
        }
        for (id, send) in &state.sends {
            if send.conn == conn && send.awaiting_auth.is_some() {
                waiting.push(Waiting::Send(*id));
            }
        }
        waiting
    }

    /// Ends what waited for an AUTH that did not happen, each with the
    /// relay's message: its own `auth-required:` text, or the AUTH refusal.
    fn fail_waiting(&self, waiting: Vec<Waiting>, refusal: Option<String>) {
        for item in waiting {
            match item {
                Waiting::Subscription(id, message) => {
                    let mut state = self.lock();
                    let message = refusal.clone().unwrap_or(message);
                    let ended = Self::close_subscription(&mut state, id, &message);
                    drop(state);
                    for (value, notification) in ended {
                        notification.notify();
                        value.close();
                    }
                }
                Waiting::Count(id) => {
                    let count = self.lock().counts.remove(&id);
                    if let Some(count) = count {
                        let message = refusal.clone().or(count.awaiting_auth).unwrap_or_default();
                        if let Some(answer) = count.answer {
                            let _ = answer.send(Err(message));
                        }
                    }
                }
                Waiting::Send(id) => {
                    let send = self.lock().sends.remove(&id);
                    if let Some(send) = send {
                        let message = refusal.clone().or(send.awaiting_auth).unwrap_or_default();
                        if let Some(answer) = send.answer {
                            let _ = answer.send(Sent::Refused { message });
                        }
                    }
                }
            }
        }
    }

    /// The relay's `OK` for an AUTH event or for a send: an AUTH answer moves
    /// the connection's AUTH state; a send answer ends the send, or routes it
    /// to the connection that can authenticate as its author.
    pub(super) fn on_ok(
        self: &Arc<Self>,
        conn: Conn,
        event_id: EventId,
        accepted: bool,
        message: String,
    ) {
        let mut state = self.lock();
        let Some(current) = state.conns.get_mut(&conn) else {
            return;
        };
        if let Auth::Sent(pending, account) = current.auth
            && pending == event_id
        {
            if accepted {
                current.auth = Auth::Done(account);
                Self::resume_waiting(&mut state, conn);
            } else {
                current.auth = Auth::Failed;
                let waiting = Self::take_waiting(&mut state, conn);
                drop(state);
                self.fail_waiting(waiting, Some(message));
            }
            return;
        }
        let main = state.main();
        let (main_auth, main_required, main_challenge) = (
            match main.auth {
                Auth::None => 0,
                Auth::Running | Auth::Sent(..) => 1,
                Auth::Done(_) => 2,
                Auth::Failed => 3,
            },
            main.required,
            main.challenge.is_some(),
        );
        let main_account = match main.auth {
            Auth::Done(account) => Some(account),
            _ => None,
        };
        let can_authenticate = state
            .conns
            .get(&conn)
            .is_some_and(ConnState::can_authenticate);
        let matching: Vec<u64> = state
            .sends
            .iter()
            .filter(|(_, send)| send.conn == conn && send.event.id == event_id)
            .map(|(id, _)| *id)
            .collect();
        for id in matching {
            let author = state.sends[&id].event.pubkey;
            if !accepted && auth_required(&message) && !state.declined_authors.contains(&author) {
                // The main connection authenticates as this author if it has
                // no identity yet, or is already authenticating as them; a
                // second author gets a connection of their own.
                let on_main = match main_auth {
                    0 => main_challenge,
                    1 => main_required == Some(author),
                    _ => false,
                };
                match conn {
                    Conn::Main if on_main => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.awaiting_auth = Some(message.clone());
                        send.deadline = None;
                        continue;
                    }
                    Conn::Main if main_account != Some(author) => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.conn = Conn::Author(author);
                        send.deadline = None;
                        self.author_connection(&mut state, author);
                        continue;
                    }
                    Conn::Author(_) if can_authenticate => {
                        let send = state.sends.get_mut(&id).expect("matching send");
                        send.awaiting_auth = Some(message.clone());
                        send.deadline = None;
                        continue;
                    }
                    _ => {}
                }
            }
            let answer = state.sends.remove(&id).and_then(|send| send.answer);
            if let Some(answer) = answer {
                let message = message.clone();
                let _ = answer.send(if accepted {
                    Sent::Accepted { message }
                } else {
                    Sent::Refused { message }
                });
            }
        }
        if let Some(current) = state.conns.get(&conn) {
            current.wake.notify_one();
        }
    }

    /// AUTH succeeded: ask again for everything that waited for it.
    fn resume_waiting(state: &mut State, conn: Conn) {
        let State {
            subscriptions,
            counts,
            sends,
            conns,
            ..
        } = state;
        let current = conns.get_mut(&conn).expect("authenticated connection");
        if conn == Conn::Main {
            // Every open REQ is asked again: its answer before AUTH may have
            // left out what only an authenticated connection may see.
            for (id, subscription) in subscriptions.iter_mut() {
                if subscription.pipeline.is_some() {
                    subscription.awaiting_auth = None;
                    current.queue(OutboundFrame::Req {
                        subscription_id: sub_id(*id),
                        filters: subscription.filters.clone(),
                    });
                }
            }
            for (id, count) in counts.iter_mut() {
                if count.awaiting_auth.take().is_some() {
                    current.queue(OutboundFrame::Count {
                        subscription_id: count_id(*id),
                        filters: count.filters.clone(),
                    });
                }
            }
        }
        for send in sends.values_mut().filter(|send| send.conn == conn) {
            if send.awaiting_auth.take().is_some() {
                current.queue(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
    }
}
