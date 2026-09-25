//! A relay's connection: the actor that connects with backoff, writes what
//! the relay should be told, routes what it answers, and keeps the state a
//! connection's readiness changes.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nostr::prelude::Event;
use tokio::sync::{Notify, watch};
use tokio::time::Instant;

use super::auth::auth_required;
use super::{
    Auth, Conn, ConnState, Count, Id, PipelineItem, Shared, State, count_id, parse_sub, sub_id,
};
use crate::transport::{BoxFuture, TransportSession};
use crate::wire::{InboundFrame, OutboundFrame};

impl Shared {
    pub(super) fn ensure_main(self: &Arc<Self>) {
        if self.is_shutdown() || self.main_running.swap(true, Ordering::AcqRel) {
            return;
        }
        self.tasks.spawn(run_conn(Arc::clone(self), Conn::Main));
    }

    fn needed(&self, conn: Conn) -> bool {
        if self.demands.load(Ordering::Acquire) == 0 || self.is_shutdown() {
            return false;
        }
        match conn {
            Conn::Main => true,
            Conn::Author(_) => self.lock().sends.values().any(|send| send.conn == conn),
        }
    }

    fn wake_of(&self, conn: Conn) -> Option<Arc<Notify>> {
        self.lock()
            .conns
            .get(&conn)
            .map(|state| Arc::clone(&state.wake))
    }

    /// A new connection: tell the relay everything that is still wanted.
    fn ready(self: &Arc<Self>, conn: Conn, sessions: u64) {
        {
            let mut state = self.lock();
            let State {
                subscriptions,
                sends,
                counts,
                conns,
                declined_authors,
                ..
            } = &mut *state;
            let Some(current) = conns.get_mut(&conn) else {
                return;
            };
            current.ready = true;
            current.attempt = sessions;
            current.challenge = None;
            current.auth = Auth::None;
            current.required = None;
            current.declined = false;
            current.outbound.clear();
            if conn == Conn::Main {
                declined_authors.clear();
                for (id, subscription) in subscriptions.iter_mut() {
                    if subscription.pipeline.is_some() {
                        subscription.awaiting_auth = None;
                        current.outbound.push_back(OutboundFrame::Req {
                            subscription_id: sub_id(*id),
                            filters: subscription.filters.clone(),
                        });
                    }
                }
                for (id, count) in counts.iter_mut() {
                    count.awaiting_auth = None;
                    count.deadline = None;
                    current.outbound.push_back(OutboundFrame::Count {
                        subscription_id: count_id(*id),
                        filters: count.filters.clone(),
                    });
                }
            }
            for send in sends.values_mut().filter(|send| send.conn == conn) {
                send.awaiting_auth = None;
                send.deadline = None;
                current.outbound.push_back(OutboundFrame::Event {
                    event: send.event.clone(),
                });
            }
        }
        if conn == Conn::Main {
            if self
                .next_flush(conn)
                .is_some_and(|deadline| deadline <= Instant::now())
            {
                self.flush();
            }
            self.republish_all();
            let _ = self.connected.set(true);
            self.document_connected();
        }
    }

    fn disconnect(&self, conn: Conn) {
        {
            let mut state = self.lock();
            let State {
                subscriptions,
                sends,
                counts,
                conns,
                ..
            } = &mut *state;
            if let Some(current) = conns.get_mut(&conn) {
                current.ready = false;
                current.challenge = None;
                current.auth = Auth::None;
                current.required = None;
                current.outbound.clear();
            }
            if conn == Conn::Main {
                for subscription in subscriptions.values_mut() {
                    subscription.eosed = false;
                }
                for count in counts.values_mut() {
                    count.deadline = None;
                }
            }
            for send in sends.values_mut().filter(|send| send.conn == conn) {
                send.deadline = None;
            }
        }
        if conn == Conn::Main {
            self.republish_all();
            let _ = self.connected.set(false);
        }
    }

    /// The connection actor is ending: a relay nobody holds, fava shutting
    /// down, or an author connection with no sends left.
    fn retire(self: &Arc<Self>, conn: Conn) {
        let mut state = self.lock();
        let stopping = self.is_shutdown() || self.demands.load(Ordering::Acquire) == 0;
        if let Conn::Author(_) = conn {
            let sends_left = state.sends.values().any(|send| send.conn == conn);
            if sends_left && !stopping {
                self.tasks.spawn(run_conn(Arc::clone(self), conn));
                return;
            }
            state.conns.remove(&conn);
        }
        if stopping {
            state.subscriptions.clear();
            for (_, reader) in std::mem::take(&mut state.readers) {
                reader.state.close();
            }
            state
                .sends
                .retain(|_, send| send.conn != conn && conn != Conn::Main);
            if conn == Conn::Main {
                for (_, count) in std::mem::take(&mut state.counts) {
                    if let Some(answer) = count.answer {
                        let _ = answer.send(Err("fava shut down".into()));
                    }
                }
                state.notices.clear();
            }
        }
        drop(state);
        if conn == Conn::Main {
            let _ = self.connected.set(false);
        }
    }

    fn next_outbound(&self, conn: Conn) -> Option<OutboundFrame> {
        self.lock().conns.get_mut(&conn)?.outbound.pop_front()
    }

    fn next_flush(&self, conn: Conn) -> Option<Instant> {
        (conn == Conn::Main).then(|| self.lock().flush_at).flatten()
    }

    fn on_frame(self: &Arc<Self>, conn: Conn, frame: InboundFrame) {
        match frame {
            InboundFrame::Event {
                subscription_id,
                event,
            } => self.to_pipeline(conn, &subscription_id, PipelineItem::Event(event)),
            InboundFrame::Eose { subscription_id } => {
                self.to_pipeline(conn, &subscription_id, PipelineItem::Eose)
            }
            InboundFrame::Closed {
                subscription_id,
                message,
            } => self.on_closed(conn, &subscription_id, message),
            InboundFrame::Ok {
                event_id,
                accepted,
                message,
            } => self.on_ok(conn, event_id, accepted, message.unwrap_or_default()),
            InboundFrame::Auth { challenge } => {
                if let Some(current) = self.lock().conns.get_mut(&conn) {
                    // A new challenge only replaces the stored text; an AUTH
                    // in flight completes.
                    current.challenge = Some(challenge);
                    current.wake.notify_one();
                }
            }
            InboundFrame::Notice { message } => {
                self.lock()
                    .notices
                    .retain(|notices| notices.send(message.clone()).is_ok());
            }
            InboundFrame::Count {
                subscription_id,
                count,
                approximate,
            } => {
                if conn != Conn::Main {
                    return;
                }
                if let Some(Id::Count(id)) = parse_sub(&subscription_id) {
                    let answer = self
                        .lock()
                        .counts
                        .remove(&id)
                        .and_then(|count| count.answer);
                    if let Some(answer) = answer {
                        let _ = answer.send(Ok(Count { count, approximate }));
                    }
                }
            }
        }
    }

    fn to_pipeline(&self, conn: Conn, subscription: &str, item: PipelineItem) {
        if conn != Conn::Main {
            return;
        }
        let state = self.lock();
        if let Some(Id::Subscription(id)) = parse_sub(subscription)
            && let Some(subscription) = state.subscriptions.get(&id)
            && let Some(attempt) = state.conns.get(&Conn::Main).map(|conn| conn.attempt)
            && let Some(pipeline) = &subscription.pipeline
        {
            let _ = pipeline.send((attempt, item));
        }
    }

    fn on_closed(&self, conn: Conn, subscription: &str, message: String) {
        if conn != Conn::Main {
            return;
        }
        let mut state = self.lock();
        let can_authenticate = auth_required(&message) && state.main().can_authenticate();
        let attempt = state.main().attempt;
        match parse_sub(subscription) {
            Some(Id::Subscription(id)) => {
                let Some(subscription) = state.subscriptions.get_mut(&id) else {
                    return;
                };
                if can_authenticate {
                    subscription.awaiting_auth = Some(message);
                    state.main().wake.notify_one();
                } else if let Some(pipeline) = &subscription.pipeline {
                    let _ = pipeline.send((attempt, PipelineItem::Closed(message)));
                }
            }
            Some(Id::Count(id)) => {
                if can_authenticate {
                    if let Some(count) = state.counts.get_mut(&id) {
                        count.awaiting_auth = Some(message);
                        count.deadline = None;
                        state.main().wake.notify_one();
                    }
                } else if let Some(answer) = state.counts.remove(&id).and_then(|count| count.answer)
                {
                    let _ = answer.send(Err(message));
                }
            }
            None => {}
        }
    }

    pub(super) fn author_connection(self: &Arc<Self>, state: &mut State, author: nostr::prelude::PublicKey) {
        let conn = Conn::Author(author);
        if let Some(existing) = state.conns.get(&conn) {
            existing.wake.notify_one();
            return;
        }
        state.conns.insert(conn, ConnState::new());
        if !self.is_shutdown() {
            self.tasks.spawn(run_conn(Arc::clone(self), conn));
        }
    }
}

enum SessionEnd {
    Exit,
    Lost,
}

async fn run_conn(shared: Arc<Shared>, conn: Conn) {
    let Some(wake) = shared.wake_of(conn) else {
        return;
    };
    let mut stop = shared.stop.subscribe();
    let mut failures = 0_u32;
    let mut sessions = 0_u64;
    'connections: loop {
        if !shared.needed(conn) {
            break;
        }
        let connect = shared.transport.connect(shared.url.clone());
        tokio::pin!(connect);
        let connected = loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => break 'connections,
                _ = wake.notified() => if !shared.needed(conn) { break 'connections },
                result = &mut connect => break result,
            }
        };
        match connected {
            Ok(session) => {
                failures = 0;
                sessions += 1;
                shared.ready(conn, sessions);
                let end = run_session(&shared, conn, &wake, &mut stop, session, sessions).await;
                shared.disconnect(conn);
                if let SessionEnd::Exit = end {
                    break;
                }
            }
            Err(_) => failures += 1,
        }
        let backoff = tokio::time::sleep(Duration::from_millis(
            (100_u64 << failures.min(12)).min(300_000),
        ));
        tokio::pin!(backoff);
        loop {
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopped| *stopped) => break 'connections,
                _ = wake.notified() => if !shared.needed(conn) { break 'connections },
                _ = &mut backoff => break,
            }
        }
    }
    shared.retire(conn);
    if conn == Conn::Main {
        shared.main_running.store(false, Ordering::Release);
        if shared.demands.load(Ordering::Acquire) > 0 {
            shared.ensure_main();
        }
    }
}

async fn run_session(
    shared: &Arc<Shared>,
    conn: Conn,
    wake: &Notify,
    stop: &mut watch::Receiver<bool>,
    session: TransportSession,
    attempt: u64,
) -> SessionEnd {
    let TransportSession {
        writer,
        mut incoming,
    } = session;
    let mut authenticating: Option<BoxFuture<Result<Event, String>>> = None;
    let end = 'session: loop {
        while let Some(frame) = shared.next_outbound(conn) {
            let written = writer.write(frame.clone());
            tokio::pin!(written);
            let written = loop {
                tokio::select! {
                    biased;
                    _ = stop.wait_for(|stopped| *stopped) => break 'session SessionEnd::Exit,
                    _ = wake.notified() => {
                        if !shared.needed(conn) {
                            break 'session SessionEnd::Exit;
                        }
                    }
                    written = &mut written => break written,
                }
            };
            if written.is_err() {
                break 'session SessionEnd::Lost;
            }
            shared.written(conn, &frame);
        }
        if authenticating.is_none()
            && let Some((challenge, required)) = shared.auth_wanted(conn)
        {
            let relay = Arc::clone(shared);
            authenticating = Some(Box::pin(async move {
                relay.authenticate(attempt, challenge, required).await
            }));
        }
        let deadline = shared.next_deadline(conn);
        let flush_at = shared.next_flush(conn);
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => break SessionEnd::Exit,
            _ = wake.notified() => if !shared.needed(conn) { break SessionEnd::Exit },
            result = async { authenticating.as_mut().expect("guarded AUTH").as_mut().await }, if authenticating.is_some() => {
                authenticating = None;
                shared.auth_result(conn, result);
            }
            _ = async { tokio::time::sleep_until(deadline.expect("guarded deadline")).await }, if deadline.is_some() => {
                shared.expire(conn);
            }
            _ = async { tokio::time::sleep_until(flush_at.expect("guarded flush")).await }, if flush_at.is_some() => {
                shared.flush();
            }
            frame = incoming.recv() => match frame {
                Some(Ok(frame)) => shared.on_frame(conn, frame),
                Some(Err(_)) | None => break SessionEnd::Lost,
            }
        }
    };
    writer.close().await;
    end
}
