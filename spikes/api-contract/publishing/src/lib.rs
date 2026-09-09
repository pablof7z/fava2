//! API-only publishing contract spike.
//!
//! Every Fava-facing name and field is a proposal. The only concrete external
//! types are `nostr` 0.45.3's event-builder, event, key, public-key, and
//! relay-url types. There is no persistence, transport, router, executor, or
//! recovery here.

use std::collections::BTreeSet;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use nostr::prelude::{Event, EventBuilder, FinalizeEvent, Keys, PublicKey, RelayUrl};

/// App-wide, process-local completion configuration.
///
/// `D` remains concrete so callers can pass a capturing closure in the field
/// literal. It is deliberately not serializable queue data.
pub struct PublishSettings<D: Fn(&PublicationState) -> bool> {
    pub done_when: D,
}

type DefaultDoneWhen = fn(&PublicationState) -> bool;

/// Omitted relays mean automatic routing; `Some(vec![])` is rejected on await.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Scope {
    pub relays: Option<Vec<RelayUrl>>,
}

/// Current destination discovery, exposed to the completion function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoutingState {
    /// Current automatic route lookup has not produced its finished result.
    AutomaticPending,
    /// Automatic routing reached its defined finished result (for example EOSE).
    AutomaticFinished { destinations: BTreeSet<RelayUrl> },
    /// Caller supplied these destinations; no automatic routing work is needed.
    Explicit { destinations: BTreeSet<RelayUrl> },
}

impl RoutingState {
    pub fn is_finished(&self) -> bool {
        !matches!(self, Self::AutomaticPending)
    }
}

/// The state presented to the app-wide `done_when` function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublicationState {
    routing: RoutingState,
    accepted_by: BTreeSet<RelayUrl>,
}

impl PublicationState {
    pub fn new(routing: RoutingState) -> Self {
        Self {
            routing,
            accepted_by: BTreeSet::new(),
        }
    }

    pub fn routing(&self) -> &RoutingState {
        &self.routing
    }

    pub fn accepted_by(&self) -> &BTreeSet<RelayUrl> {
        &self.accepted_by
    }

    pub fn accepted_by_relay(mut self, relay: RelayUrl) -> Self {
        self.accepted_by.insert(relay);
        self
    }

    pub fn is_complete<D>(&self, settings: &PublishSettings<D>) -> bool
    where
        D: Fn(&PublicationState) -> bool,
    {
        // The coordinator owns this gate, so application policy cannot finish
        // automatic work before the current routing result has finished.
        self.routing.is_finished() && (settings.done_when)(self)
    }
}

/// Proposed default: two distinct successes, except the sole explicit relay.
pub fn default_done_when(state: &PublicationState) -> bool {
    match state.routing() {
        RoutingState::Explicit { destinations } if destinations.len() == 1 => state
            .accepted_by()
            .contains(destinations.first().expect("one destination")),
        RoutingState::AutomaticPending
        | RoutingState::AutomaticFinished { .. }
        | RoutingState::Explicit { .. } => state.accepted_by().len() >= 2,
    }
}

/// Proposed reusable app policy: relay1, relay2, and another distinct relay.
pub fn relay1_relay2_and_another(
    relay1: RelayUrl,
    relay2: RelayUrl,
) -> impl Fn(&PublicationState) -> bool {
    move |state: &PublicationState| {
        relay1 != relay2
            && state.accepted_by().contains(&relay1)
            && state.accepted_by().contains(&relay2)
            && state
                .accepted_by()
                .iter()
                .any(|relay| relay != &relay1 && relay != &relay2)
    }
}

#[derive(Clone)]
pub enum Session {
    ReadOnly { author: PublicKey },
    Available(Keys),
    SupportedButUnavailable { author: PublicKey },
}

impl Session {
    pub fn author(&self) -> PublicKey {
        match self {
            Self::ReadOnly { author } | Self::SupportedButUnavailable { author } => *author,
            Self::Available(keys) => keys.public_key(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PendingPublication {
    pub author: PublicKey,
    pub draft: EventBuilder,
    pub state: PublicationState,
}

#[derive(Clone, Debug)]
pub struct AcceptedPublication {
    pub event: Event,
    pub state: PublicationState,
}

/// Queue materialization is observable: a draft is never represented as Event.
#[derive(Clone, Debug)]
pub enum PublicationItem {
    Pending(PendingPublication),
    Accepted(AcceptedPublication),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PublishError {
    NoSelectedSession,
    EmptyRelaySelection,
    UnsupportedSigning { author: PublicKey },
    SigningFailed,
}

pub struct Fava<D: Fn(&PublicationState) -> bool> {
    settings: PublishSettings<D>,
    queue: Arc<Mutex<Vec<PublicationItem>>>,
    selected_session: Arc<Mutex<Option<Session>>>,
}

impl Fava<DefaultDoneWhen> {
    pub fn new() -> FavaBuilder<DefaultDoneWhen> {
        FavaBuilder {
            settings: PublishSettings {
                done_when: default_done_when,
            },
            selected_session: None,
        }
    }
}

impl<D> Fava<D>
where
    D: Fn(&PublicationState) -> bool,
{
    /// Rebuild takes configuration again. The closure is process-local and not
    /// represented by any queue item.
    pub fn rebuild<N>(self, publish_settings: PublishSettings<N>) -> Fava<N>
    where
        N: Fn(&PublicationState) -> bool,
    {
        Fava {
            settings: publish_settings,
            queue: self.queue,
            selected_session: self.selected_session,
        }
    }

    pub fn with_session(&self, session: Session) -> Publisher<'_, D> {
        Publisher {
            fava: self,
            session,
            scope: Scope::default(),
        }
    }

    /// Creates an unscoped automatic-routing future. The selected session is
    /// copied before returning it, never during its first poll.
    pub fn publish(&self, draft: EventBuilder) -> PublishFuture<'_, D> {
        let session = self
            .selected_session
            .lock()
            .expect("spike selected-session lock")
            .clone()
            .ok_or(PublishError::NoSelectedSession);
        PublishFuture::new(self, session, Scope::default(), draft)
    }

    pub fn select_session(&self, session: Session) {
        *self
            .selected_session
            .lock()
            .expect("spike selected-session lock") = Some(session);
    }

    pub fn selected_author(&self) -> Option<PublicKey> {
        self.selected_session
            .lock()
            .expect("spike selected-session lock")
            .as_ref()
            .map(Session::author)
    }

    pub fn completion_reached(&self, state: &PublicationState) -> bool {
        state.is_complete(&self.settings)
    }

    pub fn publish_queue(&self) -> PublishQueue<'_, D> {
        PublishQueue { fava: self }
    }

    fn accept(
        &self,
        session: Session,
        scope: Scope,
        draft: EventBuilder,
    ) -> Result<PublicationItem, PublishError> {
        let state = state_for(&scope)?;
        let item = match session {
            Session::ReadOnly { author } => {
                return Err(PublishError::UnsupportedSigning { author });
            }
            Session::SupportedButUnavailable { author } => {
                PublicationItem::Pending(PendingPublication {
                    author,
                    draft,
                    state,
                })
            }
            Session::Available(keys) => {
                let event = draft
                    .finalize(&keys)
                    .map_err(|_| PublishError::SigningFailed)?;
                PublicationItem::Accepted(AcceptedPublication { event, state })
            }
        };
        self.queue
            .lock()
            .expect("spike queue lock")
            .push(item.clone());
        Ok(item)
    }
}

pub struct FavaBuilder<D: Fn(&PublicationState) -> bool> {
    settings: PublishSettings<D>,
    selected_session: Option<Session>,
}

impl<D> FavaBuilder<D>
where
    D: Fn(&PublicationState) -> bool,
{
    pub fn publish_settings<N>(self, settings: PublishSettings<N>) -> FavaBuilder<N>
    where
        N: Fn(&PublicationState) -> bool,
    {
        FavaBuilder {
            settings,
            selected_session: self.selected_session,
        }
    }

    pub fn selected_session(mut self, session: Session) -> Self {
        self.selected_session = Some(session);
        self
    }

    pub fn build(self) -> Fava<D> {
        Fava {
            settings: self.settings,
            queue: Arc::new(Mutex::new(Vec::new())),
            selected_session: Arc::new(Mutex::new(self.selected_session)),
        }
    }
}

/// A one-poll API-only future. Its `Result` output models async signing and
/// queue acceptance without claiming an executor or a runtime implementation.
pub struct PublishFuture<'a, D: Fn(&PublicationState) -> bool> {
    fava: &'a Fava<D>,
    session: Option<Result<Session, PublishError>>,
    scope: Scope,
    draft: Option<EventBuilder>,
}

impl<'a, D: Fn(&PublicationState) -> bool> PublishFuture<'a, D> {
    fn new(
        fava: &'a Fava<D>,
        session: Result<Session, PublishError>,
        scope: Scope,
        draft: EventBuilder,
    ) -> Self {
        Self {
            fava,
            session: Some(session),
            scope,
            draft: Some(draft),
        }
    }
}

impl<D> Future for PublishFuture<'_, D>
where
    D: Fn(&PublicationState) -> bool,
{
    type Output = Result<PublicationItem, PublishError>;

    fn poll(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Self::Output> {
        let session = self
            .session
            .take()
            .expect("publication future polled after ready")?;
        let draft = self
            .draft
            .take()
            .expect("publication future polled after ready");
        Poll::Ready(self.fava.accept(session, self.scope.clone(), draft))
    }
}

pub struct Publisher<'a, D: Fn(&PublicationState) -> bool> {
    fava: &'a Fava<D>,
    session: Session,
    scope: Scope,
}

impl<'a, D> Publisher<'a, D>
where
    D: Fn(&PublicationState) -> bool,
{
    pub fn scoped(mut self, scope: Scope) -> Self {
        self.scope = scope;
        self
    }

    /// Returns a future whose output carries submission/signing failure.
    pub fn publish(self, draft: EventBuilder) -> PublishFuture<'a, D> {
        PublishFuture::new(self.fava, Ok(self.session), self.scope, draft)
    }
}

fn state_for(scope: &Scope) -> Result<PublicationState, PublishError> {
    match &scope.relays {
        None => Ok(PublicationState::new(RoutingState::AutomaticPending)),
        Some(relays) if relays.is_empty() => Err(PublishError::EmptyRelaySelection),
        Some(relays) => Ok(PublicationState::new(RoutingState::Explicit {
            destinations: relays.iter().cloned().collect(),
        })),
    }
}

pub struct PublishQueue<'a, D: Fn(&PublicationState) -> bool> {
    fava: &'a Fava<D>,
}

/// A one-time queue read; `snapshot()` does not subscribe or start work.
#[derive(Clone, Debug)]
pub struct PublishQueueSnapshot {
    pub items: Vec<PublicationItem>,
}

/// Type-only vocabulary placeholder for a future live queue view.
///
/// It has no notifications, stream, callback, retention, or runtime behavior.
pub struct PublishQueueLive<'a, D: Fn(&PublicationState) -> bool> {
    _fava: PhantomData<&'a Fava<D>>,
}

impl<D> PublishQueue<'_, D>
where
    D: Fn(&PublicationState) -> bool,
{
    pub fn snapshot(&self) -> PublishQueueSnapshot {
        PublishQueueSnapshot {
            items: self.fava.queue.lock().expect("spike queue lock").clone(),
        }
    }

    pub fn live(&self) -> PublishQueueLive<'_, D> {
        PublishQueueLive { _fava: PhantomData }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::prelude::Kind;

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut context = Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("the API-only future must be ready"),
        }
    }

    fn relay(number: u8) -> RelayUrl {
        RelayUrl::parse(&format!("wss://relay{number}.example")).unwrap()
    }

    fn automatic_finished() -> PublicationState {
        PublicationState::new(RoutingState::AutomaticFinished {
            destinations: [relay(1), relay(2), relay(3)].into_iter().collect(),
        })
    }

    #[test]
    fn automatic_routing_must_finish_before_completion() {
        let state = PublicationState::new(RoutingState::AutomaticPending)
            .accepted_by_relay(relay(1))
            .accepted_by_relay(relay(2));
        assert!(!state.is_complete(&PublishSettings {
            done_when: default_done_when,
        }));
    }

    #[test]
    fn default_needs_two_distinct_successes_except_the_sole_explicit_relay() {
        let settings = PublishSettings {
            done_when: default_done_when,
        };
        assert!(!automatic_finished().is_complete(&settings));
        assert!(
            !automatic_finished()
                .accepted_by_relay(relay(1))
                .is_complete(&settings)
        );
        assert!(
            automatic_finished()
                .accepted_by_relay(relay(1))
                .accepted_by_relay(relay(2))
                .is_complete(&settings)
        );

        let scope = Scope {
            relays: Some(vec![relay(1)]),
            ..Default::default()
        };
        let sole = state_for(&scope).unwrap().accepted_by_relay(relay(1));
        assert!(sole.is_complete(&settings));
        assert!(!state_for(&scope).unwrap().is_complete(&settings));
    }

    #[test]
    fn custom_rule_requires_relay1_relay2_and_another() {
        let settings = PublishSettings {
            done_when: relay1_relay2_and_another(relay(1), relay(2)),
        };
        assert!(
            !automatic_finished()
                .accepted_by_relay(relay(1))
                .accepted_by_relay(relay(2))
                .is_complete(&settings)
        );
        assert!(
            automatic_finished()
                .accepted_by_relay(relay(1))
                .accepted_by_relay(relay(2))
                .accepted_by_relay(relay(3))
                .is_complete(&settings)
        );
    }

    #[test]
    fn inline_closure_field_infers_state_and_is_reinstalled_on_rebuild() {
        let observed = Arc::new(Mutex::new(Vec::new()));
        let callback_observed = Arc::clone(&observed);
        let fava = Fava::new()
            .publish_settings(PublishSettings {
                done_when: move |state| {
                    callback_observed
                        .lock()
                        .unwrap()
                        .push((state.routing().clone(), state.accepted_by().clone()));
                    false
                },
            })
            .build();
        assert!(!fava.completion_reached(&automatic_finished().accepted_by_relay(relay(1))));
        assert_eq!(observed.lock().unwrap().len(), 1);
        let rebuilt = fava.rebuild(PublishSettings {
            done_when: move |state| !state.accepted_by().is_empty(),
        });
        assert!(rebuilt.completion_reached(&automatic_finished().accepted_by_relay(relay(1))));
    }

    #[test]
    fn standalone_closure_binding_can_use_an_explicit_state_annotation() {
        let capturing_function =
            move |state: &PublicationState| state.accepted_by().contains(&relay(1));
        let settings = PublishSettings {
            done_when: capturing_function,
        };
        assert!(
            automatic_finished()
                .accepted_by_relay(relay(1))
                .is_complete(&settings)
        );
    }

    #[test]
    fn readonly_rejects_before_queueing_but_unavailable_supported_signer_queues_pending() {
        let keys = Keys::generate();
        let fava = Fava::new().build();
        let builder = EventBuilder::new(Kind::TextNote, "draft");
        let rejected = block_on(
            fava.with_session(Session::ReadOnly {
                author: keys.public_key(),
            })
            .publish(builder.clone()),
        );
        assert!(matches!(
            rejected,
            Err(PublishError::UnsupportedSigning { author }) if author == keys.public_key()
        ));
        assert!(fava.publish_queue().snapshot().items.is_empty());

        let queued = block_on(
            fava.with_session(Session::SupportedButUnavailable {
                author: keys.public_key(),
            })
            .publish(builder),
        )
        .unwrap();
        assert!(matches!(queued, PublicationItem::Pending(_)));
        assert!(matches!(
            fava.publish_queue().snapshot().items.as_slice(),
            [PublicationItem::Pending(_)]
        ));
    }

    #[test]
    fn explicitly_empty_scoped_relays_reject_on_await_before_queueing() {
        let keys = Keys::generate();
        let fava = Fava::new().build();
        let result = block_on(
            fava.with_session(Session::Available(keys))
                .scoped(Scope {
                    relays: Some(vec![]),
                    ..Default::default()
                })
                .publish(EventBuilder::new(Kind::TextNote, "draft")),
        );
        assert!(matches!(result, Err(PublishError::EmptyRelaySelection)));
        assert!(fava.publish_queue().snapshot().items.is_empty());
    }

    #[test]
    fn scoped_publish_uses_struct_literal_scope_and_result_future() {
        let keys = Keys::generate();
        let fava = Fava::new().build();
        let item = block_on(async {
            fava.with_session(Session::Available(keys.clone()))
                .scoped(Scope {
                    relays: Some(vec![relay(1), relay(2)]),
                    ..Default::default()
                })
                .publish(EventBuilder::new(Kind::TextNote, "signed"))
                .await
        })
        .unwrap();
        match item {
            PublicationItem::Accepted(accepted) => {
                assert_eq!(accepted.event.pubkey, keys.public_key())
            }
            PublicationItem::Pending(_) => panic!("available signer must sign"),
        }
    }

    #[test]
    fn unscoped_future_keeps_alices_author_when_selected_session_switches_before_await() {
        let alice = Keys::generate();
        let bob = Keys::generate();
        let fava = Fava::new()
            .selected_session(Session::Available(alice.clone()))
            .build();
        let publication = fava.publish(EventBuilder::new(Kind::TextNote, "created by Alice"));
        fava.select_session(Session::Available(bob.clone()));
        assert_eq!(fava.selected_author(), Some(bob.public_key()));

        let item = block_on(async { publication.await }).unwrap();
        match item {
            PublicationItem::Accepted(accepted) => {
                assert_eq!(accepted.event.pubkey, alice.public_key())
            }
            PublicationItem::Pending(_) => {
                panic!("Alice was available when the future was created")
            }
        }
        assert!(matches!(
            fava.publish_queue().snapshot().items.as_slice(),
            [PublicationItem::Accepted(AcceptedPublication { event, .. })] if event.pubkey == alice.public_key()
        ));
    }

    #[test]
    fn queue_snapshot_and_live_placeholder_are_named_without_notifications() {
        let fava = Fava::new().build();
        assert!(fava.publish_queue().snapshot().items.is_empty());
        let _: PublishQueueLive<'_, _> = fava.publish_queue().live();
    }
}
