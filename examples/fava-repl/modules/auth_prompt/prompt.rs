//! Interactive NIP-42 `AuthenticationPolicy` state for `AuthPrompt`.

use std::sync::{Arc, Mutex, MutexGuard};

use fava::{PreparedAuthPolicy, Session};
use fava_live::{Live, Value as LiveValue};
use fava_primitives::{PublicKey, RelayUrl};
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use fava_signer::Signer;
use serde_json::json;
use tokio::sync::oneshot;

use crate::value::{LiveView, Value};

struct PendingEntry {
    id: u64,
    relay: RelayUrl,
    challenge: String,
    account: Option<PublicKey>,
    session: Option<Live<Option<Session>>>,
    reply: oneshot::Sender<Option<AuthenticationDecision>>,
}

/// Read-only snapshot of one pending challenge for rendering and cards.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingSnapshot {
    pub(super) id: u64,
    pub(super) relay: RelayUrl,
    pub(super) challenge: String,
    pub(super) account: Option<PublicKey>,
    pub(super) has_signer: bool,
}

fn resolve_signer(
    account: Option<PublicKey>,
    session: Option<&Live<Option<Session>>>,
) -> Option<Arc<dyn Signer>> {
    let account = account?;
    let current = session?.snapshot();
    match current.as_ref() {
        Some(Session::Signer(signer)) if signer.public_key() == account => Some(Arc::clone(signer)),
        _ => None,
    }
}

impl PendingEntry {
    fn snapshot(&self) -> PendingSnapshot {
        PendingSnapshot {
            id: self.id,
            relay: self.relay.clone(),
            challenge: self.challenge.clone(),
            account: self.account,
            has_signer: resolve_signer(self.account, self.session.as_ref()).is_some(),
        }
    }
}

/// One settled decision made through [`AuthPrompt`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DecisionRecord {
    pub(super) id: u64,
    pub(super) relay: RelayUrl,
    pub(super) account: Option<PublicKey>,
    pub(super) decision: &'static str,
}

struct State {
    next_id: u64,
    revision: u64,
    pending: Vec<PendingEntry>,
    history: Vec<DecisionRecord>,
}

struct Shared {
    state: Mutex<State>,
    revision: LiveValue<u64>,
}

/// An interactive NIP-42 [`AuthenticationPolicy`]: queues incoming relay challenges for manual
/// approval, decline, or pass-through and notifies live views whenever the queue or history changes.
#[derive(Clone)]
pub(super) struct AuthPrompt(Arc<Shared>);

impl AuthPrompt {
    pub(super) fn new() -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                next_id: 1,
                revision: 0,
                pending: Vec::new(),
                history: Vec::new(),
            }),
            revision: LiveValue::new(0),
        }))
    }

    pub(super) fn policy(&self) -> PreparedAuthPolicy {
        let prompt = self.clone();
        PreparedAuthPolicy::new(move |ctx| BoundAuthPrompt {
            prompt: prompt.clone(),
            session: ctx.session(),
        })
    }

    #[cfg(test)]
    pub(super) fn bound_policy(
        &self,
        session: Live<Option<Session>>,
    ) -> Arc<dyn AuthenticationPolicy> {
        Arc::new(BoundAuthPrompt {
            prompt: self.clone(),
            session,
        })
    }

    pub(super) fn revision_live(&self) -> Live<u64> {
        self.0.revision.live()
    }

    pub(super) fn pending(&self) -> Vec<PendingSnapshot> {
        lock(&self.0.state)
            .pending
            .iter()
            .map(PendingEntry::snapshot)
            .collect()
    }

    pub(super) fn pending_count(&self) -> usize {
        lock(&self.0.state).pending.len()
    }

    pub(super) fn history(&self) -> Vec<DecisionRecord> {
        lock(&self.0.state).history.clone()
    }

    pub(super) fn history_count(&self) -> usize {
        lock(&self.0.state).history.len()
    }

    pub(super) fn snapshot(&self) -> (Vec<PendingSnapshot>, Vec<DecisionRecord>) {
        let state = lock(&self.0.state);
        let pending = state.pending.iter().map(PendingEntry::snapshot).collect();
        let history = state.history.clone();
        (pending, history)
    }

    pub(super) fn pending_view(&self) -> LiveView {
        let prompt = self.clone();
        LiveView::new(self.revision_live(), move |_| {
            Value::from_json(pending_json(&prompt.pending()))
        })
    }

    pub(super) fn history_view(&self) -> LiveView {
        let prompt = self.clone();
        LiveView::new(self.revision_live(), move |_| {
            Value::from_json(history_json(&prompt.history()))
        })
    }

    pub(super) fn approve(&self, id: u64) -> Result<(), String> {
        let (reply, signer, notification) = {
            let mut state = lock(&self.0.state);
            let index = state
                .pending
                .iter()
                .position(|entry| entry.id == id)
                .ok_or_else(|| format!("no pending auth challenge #{id}"))?;
            let Some(signer) = resolve_signer(
                state.pending[index].account,
                state.pending[index].session.as_ref(),
            ) else {
                return Err(format!(
                    "auth challenge #{id} has no signer; use approve_as({id}, signer)"
                ));
            };
            let entry = state.pending.remove(index);
            state.history.push(DecisionRecord {
                id: entry.id,
                relay: entry.relay,
                account: Some(signer.public_key()),
                decision: "approved",
            });
            let notification = bump_revision(&mut state, &self.0.revision);
            (entry.reply, signer, notification)
        };
        let _ = reply.send(Some(AuthenticationDecision::Authenticate { signer }));
        if let Some(notification) = notification {
            notification.notify();
        }
        Ok(())
    }

    pub(super) fn approve_as(&self, id: u64, signer: Arc<dyn Signer>) -> Result<(), String> {
        let (reply, notification) = {
            let mut state = lock(&self.0.state);
            let index = state
                .pending
                .iter()
                .position(|entry| entry.id == id)
                .ok_or_else(|| format!("no pending auth challenge #{id}"))?;
            let entry = state.pending.remove(index);
            state.history.push(DecisionRecord {
                id: entry.id,
                relay: entry.relay,
                account: Some(signer.public_key()),
                decision: "approved",
            });
            let notification = bump_revision(&mut state, &self.0.revision);
            (entry.reply, notification)
        };
        let _ = reply.send(Some(AuthenticationDecision::Authenticate { signer }));
        if let Some(notification) = notification {
            notification.notify();
        }
        Ok(())
    }

    pub(super) fn decline(&self, id: u64) -> Result<(), String> {
        self.settle_without_signer(id, Some(AuthenticationDecision::Decline), "declined")
    }

    pub(super) fn pass(&self, id: u64) -> Result<(), String> {
        self.settle_without_signer(id, None, "passed")
    }

    fn settle_without_signer(
        &self,
        id: u64,
        decision: Option<AuthenticationDecision>,
        label: &'static str,
    ) -> Result<(), String> {
        let (reply, notification) = {
            let mut state = lock(&self.0.state);
            let index = state
                .pending
                .iter()
                .position(|entry| entry.id == id)
                .ok_or_else(|| format!("no pending auth challenge #{id}"))?;
            let entry = state.pending.remove(index);
            state.history.push(DecisionRecord {
                id: entry.id,
                relay: entry.relay,
                account: entry.account,
                decision: label,
            });
            let notification = bump_revision(&mut state, &self.0.revision);
            (entry.reply, notification)
        };
        let _ = reply.send(decision);
        if let Some(notification) = notification {
            notification.notify();
        }
        Ok(())
    }
    pub(super) fn decide_with_session(
        &self,
        challenge: AuthenticationChallenge,
        session: Option<Live<Option<Session>>>,
    ) -> AuthenticationDecisionFuture {
        let shared = Arc::clone(&self.0);
        let (tx, rx) = oneshot::channel();
        let (id, notification) = {
            let mut state = lock(&shared.state);
            let id = state.next_id;
            state.next_id += 1;
            state.pending.push(PendingEntry {
                id,
                relay: challenge.relay,
                challenge: challenge.challenge,
                account: challenge.account,
                session,
                reply: tx,
            });
            let notification = bump_revision(&mut state, &shared.revision);
            (id, notification)
        };
        if let Some(notification) = notification {
            notification.notify();
        }
        let guard = CancelGuard {
            shared,
            id,
            settled: false,
        };
        Box::pin(async move {
            let mut guard = guard;
            let decision = rx.await.ok().flatten();
            guard.settled = true;
            decision
        })
    }
}

struct BoundAuthPrompt {
    prompt: AuthPrompt,
    session: Live<Option<Session>>,
}

impl AuthenticationPolicy for BoundAuthPrompt {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        self.prompt
            .decide_with_session(challenge, Some(self.session.clone()))
    }
}

/// Removes an undecided challenge when the relay drops the `decide` future (e.g. on disconnect).
struct CancelGuard {
    shared: Arc<Shared>,
    id: u64,
    settled: bool,
}

impl Drop for CancelGuard {
    fn drop(&mut self) {
        if self.settled {
            return;
        }
        let notification = {
            let mut state = lock(&self.shared.state);
            let before = state.pending.len();
            state.pending.retain(|entry| entry.id != self.id);
            if state.pending.len() != before {
                bump_revision(&mut state, &self.shared.revision)
            } else {
                None
            }
        };
        if let Some(notification) = notification {
            notification.notify();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn bump_revision(
    state: &mut State,
    revision: &LiveValue<u64>,
) -> Option<fava_live::Notification<u64>> {
    state.revision += 1;
    revision.set_notify_later(state.revision).ok()
}

pub(super) fn pending_json(entries: &[PendingSnapshot]) -> serde_json::Value {
    entries
        .iter()
        .map(|entry| {
            json!({
                "id": entry.id,
                "relay": entry.relay.to_string(),
                "challenge": entry.challenge,
                "account": entry.account.map(|key| key.to_hex()),
                "has_signer": entry.has_signer,
            })
        })
        .collect()
}

pub(super) fn history_json(records: &[DecisionRecord]) -> serde_json::Value {
    records
        .iter()
        .map(|record| {
            json!({
                "id": record.id,
                "relay": record.relay.to_string(),
                "account": record.account.map(|key| key.to_hex()),
                "decision": record.decision,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use fava_test_support::TestAccount;

    use super::*;

    fn relay(url: &str) -> RelayUrl {
        url.parse().unwrap()
    }

    fn challenge_for(url: &str, text: &str, account: &TestAccount) -> AuthenticationChallenge {
        AuthenticationChallenge {
            relay: relay(url),
            challenge: text.to_owned(),
            account: Some(account.public_key()),
        }
    }

    fn anonymous_challenge(url: &str, text: &str) -> AuthenticationChallenge {
        AuthenticationChallenge {
            relay: relay(url),
            challenge: text.to_owned(),
            account: None,
        }
    }

    #[tokio::test]
    async fn approve_authenticates_when_logged_in_signer_matches_and_records_history() {
        let prompt = AuthPrompt::new();
        let alice = TestAccount::new("auth-prompt-approve");
        let session = LiveValue::new(Some(Session::from(alice.signer())));
        let policy = prompt.bound_policy(session.live());
        let mut changes = prompt.revision_live().changes();

        let future = policy.decide(challenge_for("wss://auth.example", "ch-1", &alice));
        changes.changed().await.unwrap();
        assert_eq!(prompt.pending_count(), 1);
        let pending = prompt.pending();
        assert_eq!(pending[0].id, 1);
        assert_eq!(pending[0].relay, relay("wss://auth.example"));
        assert_eq!(pending[0].challenge, "ch-1");
        assert_eq!(pending[0].account, Some(alice.public_key()));
        assert!(pending[0].has_signer);

        prompt.approve(1).unwrap();
        changes.changed().await.unwrap();

        match future.await {
            Some(AuthenticationDecision::Authenticate { signer }) => {
                assert_eq!(signer.public_key(), alice.public_key());
            }
            other => panic!("expected Authenticate, got {other:?}"),
        }
        assert_eq!(prompt.pending_count(), 0);
        let history = prompt.history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, 1);
        assert_eq!(history[0].relay, relay("wss://auth.example"));
        assert_eq!(history[0].account, Some(alice.public_key()));
        assert_eq!(history[0].decision, "approved");
    }

    #[tokio::test]
    async fn approve_without_signer_errors_and_leaves_entry_pending_for_approve_as() {
        let prompt = AuthPrompt::new();
        let bob = TestAccount::new("auth-prompt-approve-as");
        let session = LiveValue::new(None);
        let policy = prompt.bound_policy(session.live());

        let future = policy.decide(anonymous_challenge("wss://anon.example", "ch-anon"));
        assert_eq!(prompt.pending_count(), 1);
        assert!(!prompt.pending()[0].has_signer);

        let error = prompt.approve(1).unwrap_err();
        assert!(error.contains("approve_as"), "{error}");
        assert_eq!(
            prompt.pending_count(),
            1,
            "entry must stay pending after failed approve"
        );

        prompt.approve_as(1, bob.signer()).unwrap();
        match future.await {
            Some(AuthenticationDecision::Authenticate { signer }) => {
                assert_eq!(signer.public_key(), bob.public_key());
            }
            other => panic!("expected Authenticate via approve_as, got {other:?}"),
        }
        assert_eq!(prompt.pending_count(), 0);
        let history = prompt.history();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].account, Some(bob.public_key()));
        assert_eq!(history[0].decision, "approved");
    }

    #[tokio::test]
    async fn decline_and_pass_deliver_expected_decisions_and_history() {
        let prompt = AuthPrompt::new();
        let alice = TestAccount::new("auth-prompt-decline-pass");
        let session = LiveValue::new(Some(Session::from(alice.signer())));
        let policy = prompt.bound_policy(session.live());

        let first = policy.decide(challenge_for("wss://one.example", "c1", &alice));
        let second = policy.decide(anonymous_challenge("wss://two.example", "c2"));
        assert_eq!(prompt.pending_count(), 2);
        assert_eq!(prompt.pending()[0].id, 1);
        assert_eq!(prompt.pending()[1].id, 2);

        prompt.decline(1).unwrap();
        assert!(matches!(first.await, Some(AuthenticationDecision::Decline)));

        prompt.pass(2).unwrap();
        assert!(second.await.is_none());

        assert_eq!(prompt.pending_count(), 0);
        let history = prompt.history();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].id, 1);
        assert_eq!(history[0].decision, "declined");
        assert_eq!(history[1].id, 2);
        assert_eq!(history[1].decision, "passed");
        assert_eq!(history[1].account, None);

        // Deciding a non-existent or already-settled id fails clearly.
        let err = prompt.decline(1).unwrap_err();
        assert!(err.contains("#1"), "{err}");
    }

    #[tokio::test]
    async fn dropping_decide_future_cleans_up_pending_entry_and_notifies() {
        let prompt = AuthPrompt::new();
        let policy = prompt.bound_policy(LiveValue::new(None).live());
        let mut changes = prompt.revision_live().changes();

        let future = policy.decide(anonymous_challenge("wss://drop.example", "c-drop"));
        changes.changed().await.unwrap();
        assert_eq!(prompt.pending_count(), 1);

        drop(future);
        changes.changed().await.unwrap();
        assert_eq!(prompt.pending_count(), 0);
        assert!(prompt.pending().is_empty());
        assert!(prompt.history().is_empty());

        // Subsequent challenges continue with monotonic ids.
        let next = policy.decide(anonymous_challenge("wss://next.example", "c-next"));
        assert_eq!(prompt.pending()[0].id, 2);
        prompt.decline(2).unwrap();
        assert!(matches!(next.await, Some(AuthenticationDecision::Decline)));
    }

    #[tokio::test]
    async fn shared_prompt_tracks_each_bound_session_independently_and_reflects_logout() {
        let prompt = AuthPrompt::new();
        let alice = TestAccount::new("auth-prompt-shared-alice");
        let bob = TestAccount::new("auth-prompt-shared-bob");

        let session_a = LiveValue::new(Some(Session::from(alice.signer())));
        let session_b = LiveValue::new(Some(Session::from(bob.signer())));
        let policy_a = prompt.bound_policy(session_a.live());
        let policy_b = prompt.bound_policy(session_b.live());

        let fut_a = policy_a.decide(challenge_for("wss://a.example", "ca", &alice));
        let fut_b = policy_b.decide(challenge_for("wss://b.example", "cb", &bob));
        // Non-matching account on policy_a (Bob while Alice is logged in) has no signer.
        let fut_mismatch = policy_a.decide(challenge_for("wss://c.example", "cc", &bob));

        let pending = prompt.pending();
        assert_eq!(pending.len(), 3);
        assert!(pending[0].has_signer);
        assert!(pending[1].has_signer);
        assert!(!pending[2].has_signer);

        // Logging out session_a immediately revokes signer availability for challenge #1.
        session_a.set(None).unwrap();
        assert!(!prompt.pending()[0].has_signer);
        assert!(prompt.approve(1).is_err());
        assert_eq!(prompt.pending_count(), 3);

        // Challenge #2 still resolves from session_b independently.
        prompt.approve(2).unwrap();
        match fut_b.await {
            Some(AuthenticationDecision::Authenticate { signer }) => {
                assert_eq!(signer.public_key(), bob.public_key());
            }
            other => panic!("expected Authenticate as Bob, got {other:?}"),
        }

        prompt.decline(1).unwrap();
        prompt.decline(3).unwrap();
        assert!(matches!(fut_a.await, Some(AuthenticationDecision::Decline)));
        assert!(matches!(
            fut_mismatch.await,
            Some(AuthenticationDecision::Decline)
        ));
    }
}
