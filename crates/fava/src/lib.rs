//! Thin production assembly for autonomous Fava domain owners.
#![doc = include_str!("../README.md")]

use std::future::Future;
use std::sync::{Arc, Mutex};

use fava_accounts::{Accounts, SignError};
use fava_event_store::EventStore;
pub use fava_event_store::EventStoreError;
use fava_events::Events;
use fava_publications::{
    Publication, PublicationId, PublicationState, PublicationStore, Publications,
    PublicationsSnapshot, PublishError, StoreFailure, default_done_when,
};
use fava_relay::{AuthenticationPolicy, AuthenticationSigner, BoxFuture, Decline, Transport};
use fava_routing::{Routers, Routing};
use fava_subscriptions::Subscriptions;
use fava_transport_websocket::WebSocketTransport;
#[cfg(test)]
use nostr::prelude::RelayUrl;
use nostr::prelude::{Event, EventBuilder, Filter, PublicKey};

pub use fava_events::{AcceptError, EventRecord, Source};
pub use fava_publications::EventInput;
pub use fava_relay::{Count, Relay, RelayDocument, Req, ReqPhase, ReqState, Sent};
pub use fava_relay_pools::RelayPool;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
pub use fava_subscriptions::{
    Item, LiveFilter, RelayReply, RelayStatus, Request, Results, Subscription,
};

/// Assembly and delegation only; each domain owner retains its own truth.
///
/// Contextual operation choices are expressed only through [`Fava::scoped`].
#[derive(Clone)]
pub struct Fava {
    accounts: Accounts,
    events: Events,
    subscriptions: Subscriptions,
    publications: Publications,
    relays: RelayPool,
    routing: Routing,
    defaults: Arc<Mutex<ResolvedScope>>,
}

struct AccountAuthenticationSigner(Accounts);

impl AuthenticationSigner for AccountAuthenticationSigner {
    fn sign(&self, account: PublicKey, builder: EventBuilder) -> BoxFuture<Result<Event, String>> {
        let accounts = self.0.clone();
        Box::pin(async move {
            let signing = accounts.wait_and_sign(builder, account);
            let mut changes = signing.live();
            loop {
                match signing.snapshot().as_ref() {
                    Some(Ok(event)) => return Ok(event.clone()),
                    Some(Err(error)) => return Err(error.to_string()),
                    None => changes.changed().await.map_err(|_| {
                        "Accounts closed before authentication signing completed".to_string()
                    })?,
                }
            }
        })
    }
}

/// The two stores an app gives Fava.
pub struct Stores<C, Q> {
    /// Where accepted events are kept: an [`EventStore`].
    pub event_cache: C,
    /// Where accepted publication intent and delivery progress are kept: a
    /// [`PublicationStore`].
    pub publication_store: Q,
}

/// Builds a [`Fava`]; see [`Fava::builder`].
pub struct FavaBuilder<C, Q> {
    stores: Stores<C, Q>,
    transport: Arc<dyn Transport>,
    policy: Arc<dyn AuthenticationPolicy>,
    done_when: Box<dyn Fn(&PublicationState) -> bool + Send + Sync>,
}

impl Fava {
    /// The one way to build a Fava. Fava builds every owner itself.
    pub fn builder<C: EventStore, Q: PublicationStore>(stores: Stores<C, Q>) -> FavaBuilder<C, Q> {
        FavaBuilder {
            stores,
            transport: Arc::new(WebSocketTransport::new()),
            policy: Arc::new(Decline),
            done_when: Box::new(default_done_when),
        }
    }

    /// Atomically merges a partial operation context into the shared defaults.
    pub fn apply(&self, scope: Scope) {
        self.defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .apply(&scope)
    }

    /// Snapshots the shared defaults and applies one independent local scope.
    pub fn scoped(&self, scope: Scope) -> FavaHandle {
        let mut resolved = {
            self.defaults
                .lock()
                .expect("Fava defaults lock poisoned")
                .clone()
        };
        resolved.apply(&scope);
        self.handle(resolved)
    }

    fn default_handle(&self) -> FavaHandle {
        let resolved = self
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .clone();
        self.handle(resolved)
    }

    fn handle(&self, scope: ResolvedScope) -> FavaHandle {
        FavaHandle {
            accounts: self.accounts.clone(),
            subscriptions: self.subscriptions.clone(),
            publications: self.publications.clone(),
            scope,
        }
    }

    /// The app's relays: holding a relay from it keeps that relay connected.
    pub fn relays(&self) -> &RelayPool {
        &self.relays
    }

    /// Lists the app's routers, in the order they run, while this `Fava` is
    /// being built. `build` receives this otherwise complete `Fava`, so routers
    /// use it like any app code. Call it once.
    pub fn routers(self, build: impl FnOnce(&Self) -> Routers) -> Self {
        let routers = build(&self);
        self.routing.install(routers);
        self
    }

    pub fn accounts(&self) -> Accounts {
        self.accounts.clone()
    }
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.default_handle().sign(event)
    }
    pub fn publish(&self, event: impl Into<EventInput>) -> Result<Publication, PublishError> {
        self.default_handle().publish(event)
    }
    /// The current level of every retained publication.
    pub fn publications(&self) -> PublicationsSnapshot {
        self.publications.current()
    }
    pub fn publication(&self, id: PublicationId) -> Option<Publication> {
        self.publications
            .current()
            .publication(id)
            .map(|_| self.publications.publication(id))
    }
    /// Hands one already-signed event to Events as `Source::Local`: it is
    /// verified, saved by the store's rules and delivered to matching
    /// watches like any received event. It is not published; use `publish`
    /// to send an event to relays.
    pub fn accept(&self, event: Event) -> Result<(), AcceptError> {
        self.events
            .accept([event], Source::Local)
            .into_iter()
            .next()
            .expect("one delivery has one result")
    }
    /// Watches the current event level without opening routes or relay work.
    pub fn watch(&self, request: impl Into<Request>) -> Result<Subscription, EventStoreError> {
        self.default_handle().watch(request)
    }
    /// Returns current records from the one event level, including retained
    /// Publications, that match any filter and the resolved source policy.
    pub fn query(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, EventStoreError> {
        self.default_handle().query(filters)
    }
    /// Counts distinct current records in that same event level.
    pub fn count(&self, filters: &[Filter]) -> Result<u64, EventStoreError> {
        self.default_handle().count(filters)
    }
    /// Subscribes to the one event level over accepted Events and retained
    /// Publications, then reports every matching record that enters, changes,
    /// or leaves. The request is routed, and relays are asked for it.
    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, EventStoreError> {
        self.default_handle().subscribe(request)
    }
    /// Stops admission synchronously. Await the owned future for all assembly
    /// and domain tasks, including started blocking jobs, to release resources.
    /// A Fava that is never shut down keeps its store and connections alive.
    /// Drop independently retained owner/store/Publication handles before
    /// reopening storage; immutable snapshots may remain readable throughout.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<> {
        let subscriptions = self.subscriptions.shutdown();
        let publications = self.publications.shutdown();
        let relays = self.relays.shutdown();
        let routing = self.routing.shutdown();
        let accounts = self.accounts.shutdown();
        self.events.shutdown();
        async move {
            tokio::join!(subscriptions, publications, relays, routing, accounts);
        }
    }
}

impl<C: EventStore, Q: PublicationStore> FavaBuilder<C, Q> {
    /// The policy that answers relays' NIP-42 challenges. Default: decline
    /// every challenge.
    pub fn auth_policy(mut self, policy: impl AuthenticationPolicy) -> Self {
        self.policy = Arc::new(policy);
        self
    }

    /// Default: the WebSocket/NIP-11 transport.
    pub fn transport(mut self, transport: Arc<dyn Transport>) -> Self {
        self.transport = transport;
        self
    }

    /// What "published" means for every publication, recovered ones included:
    /// the answer of `PublicationState::published`. Default:
    /// [`default_done_when`].
    pub fn done_when(
        mut self,
        done_when: impl Fn(&PublicationState) -> bool + Send + Sync + 'static,
    ) -> Self {
        self.done_when = Box::new(done_when);
        self
    }

    /// Builds Accounts, Events, the relay pool, Routing, Publications and
    /// Subscriptions. Loads publication records and resumes unfinished work.
    pub fn build(self) -> Result<Fava, StoreFailure> {
        let Self {
            stores,
            transport,
            policy,
            done_when,
        } = self;
        let accounts = Accounts::new();
        let events = Events::new(stores.event_cache);
        let signer: Arc<dyn AuthenticationSigner> =
            Arc::new(AccountAuthenticationSigner(accounts.clone()));
        let relays = RelayPool::new({
            let events = events.clone();
            move |url| {
                Relay::with_authentication(
                    url,
                    transport.clone(),
                    events.clone(),
                    policy.clone(),
                    signer.clone(),
                )
            }
        });
        let routing = Routing::new();
        let publications = Publications::new(
            stores.publication_store,
            accounts.clone(),
            events.clone(),
            relays.clone(),
            routing.clone(),
            done_when,
        )?;
        let subscriptions = Subscriptions::new(events.clone(), publications.clone())
            .with_relays(Some(routing.clone()), relays.clone());
        Ok(Fava {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            routing,
            defaults: Arc::new(Mutex::new(ResolvedScope::default())),
        })
    }
}

/// A cloneable snapshot of Fava's operation context.
///
/// A handle can perform operations but cannot mutate Fava's shared defaults.
///
/// ```compile_fail
/// # use fava::{FavaHandle, Scope};
/// fn handles_do_not_apply_defaults(handle: &FavaHandle) {
///     handle.apply(Scope::default());
/// }
/// ```
#[derive(Clone)]
pub struct FavaHandle {
    accounts: Accounts,
    subscriptions: Subscriptions,
    publications: Publications,
    scope: ResolvedScope,
}

impl FavaHandle {
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.accounts.sign(event, self.scope.account())
    }

    pub fn publish(&self, event: impl Into<EventInput>) -> Result<Publication, PublishError> {
        self.publications.publish(event, self.scope.clone())
    }

    pub fn query(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, EventStoreError> {
        self.subscriptions.query(filters, self.scope.clone())
    }

    pub fn count(&self, filters: &[Filter]) -> Result<u64, EventStoreError> {
        self.subscriptions.count(filters, self.scope.clone())
    }

    pub fn watch(&self, request: impl Into<Request>) -> Result<Subscription, EventStoreError> {
        self.subscriptions.watch(request, self.scope.clone())
    }

    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, EventStoreError> {
        self.subscriptions.subscribe(request, self.scope.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use e2e_support::MemoryPublicationStore;
    use fava_accounts::{Signer, SignerAvailability, SignerError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_relay::{
        AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
        InboundFrame, OutboundFrame, Sent,
        channel_transport::{ChannelConnection, ChannelTransport, Control},
    };
    use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{
        EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Signature, UnsignedEvent,
    };
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    const BOUND: Duration = Duration::from_secs(1);
    static NEXT_EVENT_STORE: AtomicUsize = AtomicUsize::new(0);

    fn event_store() -> SqliteEventStore<fava_event_model::SystemClock> {
        let path = std::env::temp_dir().join(format!(
            "fava-unit-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        SqliteEventStore::<fava_event_model::SystemClock>::create(path, Default::default()).unwrap()
    }

    fn app() -> (Fava, Control) {
        let (transport, control) = ChannelTransport::new();
        let fava = Fava::builder(Stores {
            event_cache: event_store(),
            publication_store: MemoryPublicationStore::new(),
        })
        .transport(transport)
        .build()
        .unwrap();
        (fava, control)
    }

    struct FailingSigner(Keys);

    impl Signer for FailingSigner {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }

        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            Err(SignerError::new("injected signing failure"))
        }
    }

    struct UnavailableSigner(Keys);

    impl Signer for UnavailableSigner {
        fn public_key(&self) -> PublicKey {
            self.0.public_key()
        }

        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Unavailable
        }

        fn sign(&self, _: UnsignedEvent) -> Result<Event, SignerError> {
            panic!("an unavailable signer must not be called")
        }
    }

    fn assert_pending_once(future: &mut (impl Future + Unpin), message: &str) {
        let mut context = Context::from_waker(Waker::noop());
        assert!(
            matches!(std::pin::Pin::new(future).poll(&mut context), Poll::Pending),
            "{message}"
        );
    }

    async fn next_level_event(
        subscription: &mut Subscription,
        expected: EventId,
        retained: EventId,
    ) -> EventRecord {
        tokio::time::timeout(BOUND, async {
            loop {
                match subscription.next().await {
                    Some(Item::Event(record)) if record.event().id == expected => return record,
                    Some(Item::Removed(removed)) if removed == retained => {
                        panic!("retained event {retained} was removed")
                    }
                    Some(_) => {}
                    None => panic!("event observation closed"),
                }
            }
        })
        .await
        .expect("event observation did not reach the later level edge")
    }

    async fn next_level_barrier_without_restream(
        subscription: &mut Subscription,
        barrier: EventId,
        retained: EventId,
    ) -> EventRecord {
        tokio::time::timeout(BOUND, async {
            loop {
                match subscription.next().await {
                    Some(Item::Event(record)) if record.event().id == barrier => return record,
                    Some(Item::Event(record)) if record.event().id == retained => {
                        panic!("retained event {retained} was streamed again")
                    }
                    Some(Item::Removed(removed)) if removed == retained => {
                        panic!("retained event {retained} was removed")
                    }
                    Some(_) => {}
                    None => panic!("event observation closed"),
                }
            }
        })
        .await
        .expect("event observation did not reach the later level barrier")
    }

    fn relay() -> RelayUrl {
        "wss://relay.example".parse().unwrap()
    }

    async fn connect(control: &mut Control) -> ChannelConnection {
        tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .expect("no connection was opened")
            .unwrap()
            .succeed()
    }

    async fn written(connection: &mut ChannelConnection) -> OutboundFrame {
        let write = tokio::time::timeout(BOUND, connection.writes.recv())
            .await
            .expect("nothing was written")
            .unwrap();
        let frame = write.frame.clone();
        write.complete();
        frame
    }

    struct AllowRequired;

    impl AuthenticationPolicy for AllowRequired {
        fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
            Box::pin(async move {
                challenge
                    .required_account
                    .map_or(AuthenticationDecision::Decline, |account| {
                        AuthenticationDecision::Authenticate { account }
                    })
            })
        }
    }

    #[tokio::test]
    async fn scoped_subscription_carries_account_to_distinct_read_connections() {
        let alice = Keys::generate();
        let bob = Keys::generate();
        let (transport, mut control) = ChannelTransport::new();
        let fava = Fava::builder(Stores {
            event_cache: event_store(),
            publication_store: MemoryPublicationStore::new(),
        })
        .transport(transport)
        .auth_policy(AllowRequired)
        .build()
        .unwrap();
        fava.accounts()
            .add_signer(Arc::new(LocalSigner::new(alice.clone())))
            .unwrap();
        fava.accounts()
            .add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        let scoped = |account| {
            fava.scoped(Scope {
                account: Update::set(Some(account)),
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
            })
        };

        let _bob_subscription = scoped(bob.public_key())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let mut bob_connection = connect(&mut control).await;
        assert!(matches!(
            written(&mut bob_connection).await,
            OutboundFrame::Req { .. }
        ));
        bob_connection
            .incoming
            .send(Ok(InboundFrame::Auth {
                challenge: "bob".into(),
            }))
            .await
            .unwrap();
        let OutboundFrame::Auth { event } = written(&mut bob_connection).await else {
            panic!("expected Bob AUTH");
        };
        assert_eq!(event.pubkey, bob.public_key());

        let _alice_subscription = scoped(alice.public_key())
            .subscribe(Filter::new().kind(Kind::TextNote))
            .unwrap();
        let mut alice_connection = connect(&mut control).await;
        assert!(matches!(
            written(&mut alice_connection).await,
            OutboundFrame::Req { .. }
        ));
    }

    #[tokio::test]
    async fn history_free_relayless_subscription_observes_future_allowed_relay_events() {
        let (fava, mut control) = app();
        let relay_url = relay();
        let filter = Filter::new().kind(Kind::TextNote);
        let observer = fava
            .scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
                    cache: Some(false),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .subscribe(filter.clone())
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
                .await
                .is_err(),
            "relay-work false opened a connection"
        );

        let _driver = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay_url])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .subscribe(filter)
            .unwrap();
        let mut connection = connect(&mut control).await;
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected driver REQ");
        };
        let event = EventBuilder::new(Kind::TextNote, "future relay event")
            .finalize(&Keys::generate())
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: event.clone(),
            }))
            .await
            .unwrap();

        let results = observer.live();
        tokio::time::timeout(BOUND, async {
            while !results.snapshot().events.contains_key(&event.id) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("history-free observer missed the future relay event");
    }

    #[tokio::test]
    async fn event_facade_accepts_queries_counts_and_watches() {
        let (fava, _control) = app();
        let note = EventBuilder::new(Kind::TextNote, "facade")
            .finalize(&Keys::generate())
            .unwrap();

        fava.accept(note.clone()).unwrap();

        let filter = Filter::new().id(note.id);
        let records = fava.query(std::slice::from_ref(&filter)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].sources(), &BTreeSet::from([Source::Local]));
        assert_eq!(
            fava.count(std::slice::from_ref(&filter)).unwrap(),
            records.len() as u64
        );

        let watch = fava.watch(vec![filter]).unwrap();
        assert!(watch.live().snapshot().events.contains_key(&note.id));
    }

    #[tokio::test]
    async fn scoped_reads_apply_cache_and_relay_provenance_without_using_demand_fields() {
        let (fava, _control) = app();
        let allowed: RelayUrl = "wss://allowed.example".parse().unwrap();
        let other: RelayUrl = "wss://other.example".parse().unwrap();
        let local = EventBuilder::new(Kind::TextNote, "local")
            .finalize(&Keys::generate())
            .unwrap();
        let from_allowed = EventBuilder::new(Kind::TextNote, "allowed")
            .finalize(&Keys::generate())
            .unwrap();
        let from_other = EventBuilder::new(Kind::TextNote, "other")
            .finalize(&Keys::generate())
            .unwrap();
        fava.accept(local).unwrap();
        assert!(matches!(
            fava.events
                .accept([from_allowed.clone()], Source::Relay(allowed.clone()))[..],
            [Ok(())]
        ));
        assert!(matches!(
            fava.events.accept([from_other], Source::Relay(other))[..],
            [Ok(())]
        ));

        let filter = Filter::new().kind(Kind::TextNote);
        let restricted = fava.scoped(Scope {
            sources: Sources {
                relays: Some(false),
                on_relays: Some(BTreeSet::from([relay()])),
                exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                cache: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let records = restricted.query(std::slice::from_ref(&filter)).unwrap();
        let expected = BTreeSet::from([from_allowed.id]);
        assert_eq!(
            records
                .iter()
                .map(|record| record.event().id)
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(restricted.count(std::slice::from_ref(&filter)).unwrap(), 1);
        assert_eq!(
            restricted
                .watch(vec![filter.clone()])
                .unwrap()
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            expected
        );

        let future_only = fava.scoped(Scope {
            sources: Sources {
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                cache: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert!(
            future_only
                .query(std::slice::from_ref(&filter))
                .unwrap()
                .is_empty()
        );
        assert_eq!(future_only.count(std::slice::from_ref(&filter)).unwrap(), 0);
        let watch = future_only.watch(vec![filter]).unwrap();
        assert!(watch.live().snapshot().events.is_empty());

        let future = EventBuilder::new(Kind::TextNote, "future")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            fava.events.accept([future.clone()], Source::Relay(allowed))[..],
            [Ok(())]
        ));
        assert!(watch.live().snapshot().events.contains_key(&future.id));
    }

    #[tokio::test]
    async fn exclusive_reads_include_only_intended_local_publications_before_signing() {
        let (fava, _control) = app();
        let keys = Keys::generate();
        fava.accounts()
            .add_signer(Arc::new(UnavailableSigner(keys.clone())))
            .unwrap();
        fava.accounts().select_account(keys.public_key()).unwrap();
        let selected = relay();
        let other = RelayUrl::parse("wss://other.example").unwrap();
        let publish = |target: RelayUrl, content: &str| {
            fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([target])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(EventBuilder::new(Kind::TextNote, content))
            .unwrap()
        };
        let intended = publish(selected.clone(), "selected relay");
        let outside = publish(other, "other relay");
        let bare = EventBuilder::new(Kind::TextNote, "accepted locally only")
            .finalize(&keys)
            .unwrap();
        fava.accept(bare.clone()).unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let expected = intended.current().unwrap().event().id;
        assert_eq!(
            intended.current().unwrap().event().sig,
            Signature::from_byte_array([0; 64])
        );
        for cache in [false, true] {
            let handle = fava.scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    cache: Some(cache),
                    exclusive_relays: Update::set(Some(BTreeSet::from([selected.clone()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            });
            let records = handle.query(std::slice::from_ref(&filter)).unwrap();
            assert_eq!(
                records
                    .iter()
                    .map(|record| record.event().id)
                    .collect::<Vec<_>>(),
                [expected]
            );
            assert_eq!(records[0].sources(), &BTreeSet::from([Source::Local]));
            assert_eq!(handle.count(std::slice::from_ref(&filter)).unwrap(), 1);
            for read in [
                handle.watch(filter.clone()).unwrap(),
                handle.subscribe(filter.clone()).unwrap(),
            ] {
                assert_eq!(
                    read.live()
                        .snapshot()
                        .events
                        .keys()
                        .copied()
                        .collect::<Vec<_>>(),
                    [expected]
                );
            }
        }
        intended.stop().unwrap();
        outside.stop().unwrap();
        let handle = fava.scoped(Scope {
            sources: Sources {
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([selected]))),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert_eq!(
            handle.query(std::slice::from_ref(&filter)).unwrap()[0]
                .event()
                .id,
            expected
        );
        let empty = fava.scoped(Scope {
            sources: Sources {
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::new())),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert_eq!(empty.count(&[filter]).unwrap(), 0);
        assert_eq!(fava.count(&[Filter::new().id(bare.id)]).unwrap(), 1);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn exclusive_intent_is_visible_until_stop_but_not_restored_after_reopening() {
        let queue = MemoryPublicationStore::new();
        let (transport, mut control) = ChannelTransport::new();
        let fava = Fava::builder(Stores {
            event_cache: event_store(),
            publication_store: queue.clone(),
        })
        .transport(transport)
        .build()
        .unwrap();
        let scope = Scope {
            sources: Sources {
                cache: Some(false),
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay()]))),
                ..Sources::default()
            },
            ..Scope::default()
        };
        let event = EventBuilder::new(Kind::TextNote, "retained intent")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(event.clone())
            .unwrap();
        let handle = fava.scoped(scope.clone());
        let read = handle.watch(Filter::new().id(event.id)).unwrap();
        let mut connection = connect(&mut control).await;
        assert!(matches!(written(&mut connection).await,
            OutboundFrame::Event { event: sent } if sent.id == event.id));
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: false,
                message: Some("rejected".into()),
            }))
            .await
            .unwrap();
        answer_is(
            &publication,
            Sent::Refused {
                message: "rejected".into(),
            },
        )
        .await;
        publication.stop().unwrap();
        let records = handle.query(&[Filter::new().id(event.id)]).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].sources(), &BTreeSet::from([Source::Local]));
        assert!(read.live().snapshot().events.contains_key(&event.id));
        fava.shutdown().await;

        let (transport, _control) = ChannelTransport::new();
        let reopened = Fava::builder(Stores {
            event_cache: event_store(),
            publication_store: queue,
        })
        .transport(transport)
        .build()
        .unwrap();
        let records = reopened
            .scoped(scope)
            .query(&[Filter::new().id(event.id)])
            .unwrap();
        assert!(records.is_empty());
        reopened.shutdown().await;
    }

    #[tokio::test]
    async fn mixed_scope_queries_exclusive_relays_and_admits_on_relay_cache_and_other_subscription()
    {
        let (fava, mut control) = app();
        let calls = Arc::new(AtomicUsize::new(0));
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://router-ignored.example".parse().unwrap(),
            })
        });
        let a: RelayUrl = "wss://a.example".parse().unwrap();
        let b: RelayUrl = "wss://b.example".parse().unwrap();
        let c: RelayUrl = "wss://c.example".parse().unwrap();
        let d: RelayUrl = "wss://d.example".parse().unwrap();
        let note = |content| {
            EventBuilder::new(Kind::TextNote, content)
                .finalize(&Keys::generate())
                .unwrap()
        };
        let cached_a = note("cached on A");
        let rejected_d = note("not in either set");
        let local = note("local without relay attribution or destination intent");
        assert!(matches!(
            fava.events
                .accept([cached_a.clone()], Source::Relay(a.clone()))[..],
            [Ok(())]
        ));
        assert!(matches!(
            fava.events.accept([rejected_d.clone()], Source::Relay(d))[..],
            [Ok(())]
        ));
        fava.accept(local.clone()).unwrap();
        let context = fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([a.clone(), b.clone()])),
                exclusive_relays: Update::set(Some(BTreeSet::from([b.clone(), c.clone()]))),
                ..Default::default()
            },
            ..Default::default()
        });
        let filter = Filter::new().kind(Kind::TextNote);
        let mut mixed = context.subscribe(filter.clone()).unwrap();
        assert_eq!(
            mixed
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([cached_a.id])
        );
        let mut demanded = BTreeSet::new();
        let mut connections = Vec::new();
        for _ in 0..2 {
            let request = tokio::time::timeout(BOUND, control.connects.recv())
                .await
                .unwrap()
                .unwrap();
            demanded.insert(request.relay.clone());
            let mut connection = request.succeed();
            assert!(matches!(
                written(&mut connection).await,
                OutboundFrame::Req { .. }
            ));
            connections.push(connection);
        }
        assert_eq!(demanded, BTreeSet::from([b, c]));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let _other = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([a.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .subscribe(filter.clone())
            .unwrap();
        let request = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(request.relay, a);
        let mut connection = request.succeed();
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected other subscription REQ");
        };
        let future_a = note("future A from another subscription");
        connection
            .incoming
            .send(Ok(InboundFrame::Event {
                subscription_id,
                event: future_a.clone(),
            }))
            .await
            .unwrap();
        let record = next_level_event(&mut mixed, future_a.id, future_a.id).await;
        assert_eq!(record.sources(), &BTreeSet::from([Source::Relay(a)]));
        let expected = BTreeSet::from([cached_a.id, future_a.id]);
        assert_eq!(
            context
                .query(std::slice::from_ref(&filter))
                .unwrap()
                .iter()
                .map(|record| record.event().id)
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(context.count(std::slice::from_ref(&filter)).unwrap(), 2);
        assert_eq!(
            context
                .watch(filter)
                .unwrap()
                .live()
                .snapshot()
                .events
                .keys()
                .copied()
                .collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn empty_exclusive_reads_admit_on_provenance_and_retained_intent_without_network_work() {
        let (fava, mut control) = app();
        let calls = Arc::new(AtomicUsize::new(0));
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://router-ignored.example".parse().unwrap(),
            })
        });
        let a: RelayUrl = "wss://on.example".parse().unwrap();
        let keys = Keys::generate();
        fava.accounts()
            .add_signer(Arc::new(UnavailableSigner(keys.clone())))
            .unwrap();
        fava.accounts().select_account(keys.public_key()).unwrap();
        let retained = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([a.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .publish(EventBuilder::new(Kind::TextNote, "retained intent for A"))
            .unwrap();
        let retained_id = retained.current().unwrap().event().id;
        let cached = EventBuilder::new(Kind::TextNote, "cached A")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            fava.events
                .accept([cached.clone()], Source::Relay(a.clone()))[..],
            [Ok(())]
        ));
        let local = EventBuilder::new(Kind::TextNote, "bare local")
            .finalize(&Keys::generate())
            .unwrap();
        fava.accept(local.clone()).unwrap();
        let context = fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([a])),
                exclusive_relays: Update::set(Some(BTreeSet::new())),
                ..Default::default()
            },
            ..Default::default()
        });
        let filter = Filter::new().kind(Kind::TextNote);
        let observation = context.subscribe(filter.clone()).unwrap();
        tokio::time::timeout(BOUND, async {
            while !observation.live().snapshot().eose {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("empty exclusive network pass did not finish");
        let state = observation.live().snapshot();
        assert!(state.relays.is_empty());
        assert_eq!(
            state.events.keys().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([cached.id, retained_id])
        );
        assert_eq!(context.count(std::slice::from_ref(&filter)).unwrap(), 2);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(control.connects.try_recv().is_err());
        assert!(matches!(
            context.publish(local),
            Err(PublishError::NoDeliveryPath)
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn defaults_are_shared_while_handles_keep_independent_snapshots() {
        let (fava, _control) = app();
        let clone = fava.clone();
        let before = fava.scoped(Scope::default());
        let first = relay();
        let second: RelayUrl = "wss://second.example".parse().unwrap();

        let left = {
            let fava = fava.clone();
            std::thread::spawn(move || {
                fava.apply(Scope {
                    sources: Sources {
                        cache: Some(false),
                        ..Sources::default()
                    },
                    ..Scope::default()
                });
            })
        };
        let right = std::thread::spawn(move || {
            clone.apply(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([first, second])),
                    ..Sources::default()
                },
                ..Scope::default()
            });
        });
        left.join().unwrap();
        right.join().unwrap();

        let after = fava.scoped(Scope::default());
        assert!(before.scope.cache());
        assert!(before.scope.on_relays().is_empty());
        assert!(!after.scope.cache());
        assert_eq!(after.scope.on_relays().len(), 2);
        assert!(after.scope.uses_routers());
    }

    #[tokio::test]
    async fn exclusive_scope_wins_directly_and_through_shared_defaults() {
        let (fava, _control) = app();
        let on = BTreeSet::from([relay()]);
        let exclusive = BTreeSet::from(["wss://exclusive.example".parse().unwrap()]);
        fava.apply(Scope {
            sources: Sources {
                on_relays: Some(on.clone()),
                ..Default::default()
            },
            ..Default::default()
        });
        let direct = fava.scoped(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(exclusive.clone())),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(direct.scope.work_relays(), &exclusive);
        assert_eq!(direct.scope.on_relays(), &on);
        assert!(!direct.scope.uses_routers());
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(exclusive.clone())),
                ..Default::default()
            },
            ..Default::default()
        });
        assert_eq!(fava.scoped(Scope::default()).scope, direct.scope);
    }

    #[tokio::test]
    async fn applying_defaults_through_a_clone_keeps_exclusive_and_updates_other_fields() {
        let (fava, _control) = app();
        let clone = fava.clone();
        let account = Keys::generate().public_key();
        let exclusive = BTreeSet::from([relay()]);
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(exclusive.clone())),
                ..Default::default()
            },
            ..Default::default()
        });
        clone.apply(Scope {
            account: Update::set(Some(account)),
            sources: Sources {
                cache: Some(false),
                relays: Some(false),
                ..Default::default()
            },
        });
        let updated = fava.scoped(Scope::default()).scope;
        assert_eq!(updated, clone.scoped(Scope::default()).scope);
        assert_eq!(updated.account(), Some(account));
        assert_eq!(updated.exclusive_relays(), Some(&exclusive));
        assert!(!updated.cache());
        assert!(!updated.relays());
    }

    #[tokio::test]
    async fn applied_exclusive_clear_restores_discovery_without_changing_on_relays() {
        let (fava, _control) = app();
        let relays = BTreeSet::from([relay()]);

        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        });
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });

        let snapshot = fava.scoped(Scope::default());
        assert_eq!(snapshot.scope.exclusive_relays(), None);
        assert!(snapshot.scope.on_relays().is_empty());
        assert!(snapshot.scope.uses_routers());
    }

    #[tokio::test]
    async fn scoped_clear_is_local_and_explicit_values_reset_the_snapshot() {
        let (fava, _control) = app();
        let relays = BTreeSet::from([relay()]);
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let before = fava.scoped(Scope::default());

        let cleared = fava.scoped(Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert_eq!(cleared.scope.exclusive_relays(), None);
        assert!(cleared.scope.on_relays().is_empty());
        assert!(cleared.scope.uses_routers());

        let reset = fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert_eq!(reset.scope.exclusive_relays(), None);
        assert!(reset.scope.on_relays().is_empty());
        assert!(reset.scope.uses_routers());

        let shared = fava.scoped(Scope::default());
        for snapshot in [&before, &shared] {
            assert_eq!(snapshot.scope.exclusive_relays(), Some(&relays));
            assert!(snapshot.scope.on_relays().is_empty());
            assert!(!snapshot.scope.uses_routers());
        }
    }

    #[tokio::test]
    async fn scoped_account_signing_does_not_change_the_current_account() {
        let (fava, _control) = app();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let accounts = fava.accounts();
        accounts
            .add_signer(Arc::new(LocalSigner::new(alice.clone())))
            .unwrap();
        accounts
            .add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        accounts.select_account(alice.public_key()).unwrap();

        let bob_handle = fava.scoped(Scope {
            account: Update::set(Some(bob.public_key())),
            ..Scope::default()
        });
        let signed = bob_handle
            .sign(EventBuilder::new(Kind::TextNote, "as bob"))
            .unwrap();

        assert_eq!(signed.pubkey, bob.public_key());
        assert_eq!(accounts.current_account(), Some(alice.public_key()));
        assert_eq!(
            fava.sign(EventBuilder::new(Kind::TextNote, "as alice"))
                .unwrap()
                .pubkey,
            alice.public_key()
        );
    }

    #[tokio::test]
    async fn event_facade_reports_invalid_signature_and_shutdown() {
        let (fava, _control) = app();
        let valid = EventBuilder::new(Kind::TextNote, "invalid facade event")
            .finalize(&Keys::generate())
            .unwrap();
        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            valid.content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        assert!(matches!(
            fava.accept(invalid),
            Err(AcceptError::BadSignature)
        ));

        let shutdown = fava.shutdown();
        assert!(matches!(fava.accept(valid), Err(AcceptError::Closed)));
        shutdown.await;
    }

    #[tokio::test]
    async fn no_signer_zero_event_refusal_never_enters_or_wakes_the_level() {
        let (fava, _control) = app();
        let keys = Keys::generate();
        fava.accounts().add_account(keys.public_key()).unwrap();
        fava.accounts().select_account(keys.public_key()).unwrap();
        let valid = EventBuilder::new(Kind::TextNote, "zero input without signer")
            .finalize(&keys)
            .unwrap();
        let zero = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            valid.content.clone(),
            Signature::from_byte_array([0; 64]),
        );
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter.clone()).unwrap();
        let mut watch_next = Box::pin(watch.next());
        let mut subscription_next = Box::pin(subscription.next());
        assert_pending_once(&mut watch_next, "empty watch unexpectedly yielded");
        assert_pending_once(
            &mut subscription_next,
            "empty subscription unexpectedly yielded",
        );

        assert!(matches!(
            fava.publish(zero.clone()),
            Err(PublishError::NoSigner { account, .. }) if account == keys.public_key()
        ));
        assert!(fava.query(&[Filter::new().id(zero.id)]).unwrap().is_empty());
        assert_eq!(fava.count(&[Filter::new().id(zero.id)]).unwrap(), 0);

        let barrier = EventBuilder::new(Kind::TextNote, "after no-signer refusal")
            .finalize(&keys)
            .unwrap();
        fava.accept(barrier.clone()).unwrap();
        for item in [
            tokio::time::timeout(BOUND, &mut watch_next)
                .await
                .expect("watch did not reach the barrier")
                .expect("watch closed"),
            tokio::time::timeout(BOUND, &mut subscription_next)
                .await
                .expect("subscription did not reach the barrier")
                .expect("subscription closed"),
        ] {
            assert!(matches!(item, Item::Event(record) if record.event().id == barrier.id));
        }
        drop(watch_next);
        drop(subscription_next);
        assert!(!watch.live().snapshot().events.contains_key(&zero.id));
        assert!(!subscription.live().snapshot().events.contains_key(&zero.id));
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn routed_empty_enters_before_return_and_refusals_do_not_wake_the_level() {
        let keys = Keys::generate();
        {
            let (fava, _control) = app();
            let event = EventBuilder::new(Kind::TextNote, "routed empty admission")
                .finalize(&keys)
                .unwrap();
            let filter = Filter::new().id(event.id);
            let mut watch = fava.watch(filter.clone()).unwrap();
            let mut subscription = fava.subscribe(filter.clone()).unwrap();

            let publication = fava.publish(event.clone()).unwrap();
            assert!(publication.current().unwrap().routing());
            assert_eq!(publication.current().unwrap().destinations().count(), 0);
            assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 1);
            assert_eq!(
                fava.query(std::slice::from_ref(&filter)).unwrap()[0].event(),
                &event
            );
            for record in [
                next_level_event(&mut watch, event.id, event.id).await,
                next_level_event(&mut subscription, event.id, event.id).await,
            ] {
                assert_eq!(record.event(), &event);
            }
            fava.shutdown().await;
        }

        let (fava, _control) = app();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter.clone()).unwrap();
        let mut watch_next = Box::pin(watch.next());
        let mut subscription_next = Box::pin(subscription.next());
        assert_pending_once(&mut watch_next, "empty watch unexpectedly yielded");
        assert_pending_once(
            &mut subscription_next,
            "empty subscription unexpectedly yielded",
        );

        let relay_disabled = EventBuilder::new(Kind::TextNote, "relay work disabled")
            .finalize(&keys)
            .unwrap();
        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(relay_disabled.clone()),
            Err(PublishError::NoDeliveryPath)
        ));
        let unrouted_empty = EventBuilder::new(Kind::TextNote, "unrouted empty")
            .finalize(&keys)
            .unwrap();
        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::new())),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(unrouted_empty.clone()),
            Err(PublishError::NoDeliveryPath)
        ));
        for refused in [&relay_disabled, &unrouted_empty] {
            assert!(
                fava.query(&[Filter::new().id(refused.id)])
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(fava.count(&[Filter::new().id(refused.id)]).unwrap(), 0);
        }

        let barrier = EventBuilder::new(Kind::TextNote, "after delivery-path refusals")
            .finalize(&keys)
            .unwrap();
        fava.accept(barrier.clone()).unwrap();
        for item in [
            tokio::time::timeout(BOUND, &mut watch_next)
                .await
                .expect("watch did not reach the barrier")
                .expect("watch closed"),
            tokio::time::timeout(BOUND, &mut subscription_next)
                .await
                .expect("subscription did not reach the barrier")
                .expect("subscription closed"),
        ] {
            assert!(matches!(item, Item::Event(record) if record.event().id == barrier.id));
        }
        drop(watch_next);
        drop(subscription_next);
        for refused in [&relay_disabled, &unrouted_empty] {
            assert!(!watch.live().snapshot().events.contains_key(&refused.id));
            assert!(
                !subscription
                    .live()
                    .snapshot()
                    .events
                    .contains_key(&refused.id)
            );
        }
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn forged_equal_id_copy_does_not_restream_or_hide_retained_publication() {
        let (fava, _control) = app();
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "retained valid event")
            .finalize(&keys)
            .unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let (accepted_watch, _) = fava.events.watch(vec![Filter::new().id(event.id)]).unwrap();
        let mut accepted_changes = accepted_watch.live().changes();
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter).unwrap();

        let publication = fava.publish(event.clone()).unwrap();
        for record in [
            next_level_event(&mut watch, event.id, event.id).await,
            next_level_event(&mut subscription, event.id, event.id).await,
        ] {
            assert_eq!(record.event(), &event);
        }
        tokio::time::timeout(BOUND, async {
            while !accepted_watch.drain().current.contains_key(&event.id) {
                assert!(accepted_changes.changed().await.is_ok());
            }
        })
        .await
        .expect("publication event did not enter accepted storage");
        let retained = publication.current().unwrap();

        let forged = Event::new(
            event.id,
            event.pubkey,
            event.created_at,
            event.kind,
            event.tags.clone(),
            event.content.clone(),
            Signature::from_byte_array([1; 64]),
        );
        assert!(matches!(
            fava.accept(forged),
            Err(AcceptError::BadSignature)
        ));
        assert_eq!(publication.current().unwrap(), retained);

        let barrier = EventBuilder::new(Kind::TextNote, "after forged equal-id copy")
            .finalize(&keys)
            .unwrap();
        fava.accept(barrier.clone()).unwrap();
        for record in [
            next_level_barrier_without_restream(&mut watch, barrier.id, event.id).await,
            next_level_barrier_without_restream(&mut subscription, barrier.id, event.id).await,
        ] {
            assert_eq!(record.event().id, barrier.id);
        }
        assert_eq!(
            fava.query(&[Filter::new().id(event.id)]).unwrap()[0].event(),
            &event
        );
        assert_eq!(publication.current().unwrap(), retained);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn queued_builder_is_visible_but_no_event_frame_precedes_verification() {
        let (fava, mut control) = app();
        let keys = Keys::generate();
        fava.accounts()
            .add_signer(Arc::new(UnavailableSigner(keys.clone())))
            .unwrap();
        fava.accounts().select_account(keys.public_key()).unwrap();
        let relay = fava.relays().relay(relay(), None);
        let _connection_demand = relay.connect();
        let mut connection = connect(&mut control).await;
        let handle = fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.url().clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let publication = handle
            .publish(EventBuilder::new(Kind::TextNote, "queued builder"))
            .unwrap();
        let queued = publication.current().unwrap().event().clone();
        assert_eq!(queued.sig, Signature::from_byte_array([0; 64]));
        let filter = Filter::new().id(queued.id);
        assert_eq!(fava.count(std::slice::from_ref(&filter)).unwrap(), 1);
        let records = fava.query(std::slice::from_ref(&filter)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event(), &queued);
        assert_eq!(records[0].sources(), &BTreeSet::from([Source::Local]));
        assert!(
            fava.watch(filter.clone())
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&queued.id)
        );
        assert!(
            fava.subscribe(filter.clone())
                .unwrap()
                .live()
                .snapshot()
                .events
                .contains_key(&queued.id)
        );
        assert!(
            fava.events
                .watch(vec![filter.clone()])
                .unwrap()
                .1
                .is_empty()
        );

        let barrier = EventBuilder::new(Kind::TextNote, "verified relay barrier")
            .finalize(&keys)
            .unwrap();
        let _barrier_send = relay.send(barrier.clone());
        tokio::time::timeout(BOUND, async {
            loop {
                match written(&mut connection).await {
                    OutboundFrame::Event { event } if event.id == queued.id => {
                        panic!("queued all-zero event was sent to the relay")
                    }
                    OutboundFrame::Event { event } if event.id == barrier.id => break,
                    _ => {}
                }
            }
        })
        .await
        .expect("verified relay barrier was not written");
        assert!(
            fava.events
                .watch(vec![filter.clone()])
                .unwrap()
                .1
                .is_empty()
        );
        assert_eq!(publication.current().unwrap().event(), &queued);
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn publication_acceptance_failure_keeps_the_retained_event_visible() {
        let (fava, _control) = app();
        let valid = EventBuilder::new(Kind::TextNote, "retained invalid event")
            .finalize(&Keys::generate())
            .unwrap();
        let invalid = Event::new(
            valid.id,
            valid.pubkey,
            valid.created_at,
            valid.kind,
            valid.tags.clone(),
            valid.content.clone(),
            Signature::from_byte_array([1; 64]),
        );
        assert!(!invalid.verify_signature());

        let publication = fava.publish(invalid.clone()).unwrap();
        tokio::time::timeout(BOUND, async {
            loop {
                let state = publication.current().unwrap();
                if state.error().is_some() {
                    assert_eq!(state.event(), &invalid);
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("invalid-signature acceptance did not fail");
        assert_eq!(
            fava.query(&[Filter::new().id(invalid.id)]).unwrap()[0]
                .event()
                .id,
            invalid.id
        );

        publication.stop().unwrap();
        assert!(publication.current().unwrap().is_terminal());
        assert_eq!(
            fava.query(&[Filter::new().id(invalid.id)]).unwrap()[0]
                .event()
                .id,
            invalid.id
        );
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn signing_failure_remains_visible_through_watch_and_subscribe() {
        let (fava, _control) = app();
        let keys = Keys::generate();
        fava.accounts()
            .add_signer(Arc::new(FailingSigner(keys.clone())))
            .unwrap();
        fava.accounts().select_account(keys.public_key()).unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter.clone()).unwrap();

        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(EventBuilder::new(Kind::TextNote, "signing fails"))
            .unwrap();
        let failed = tokio::time::timeout(BOUND, async {
            loop {
                let state = publication.current().unwrap();
                if state.error().is_some() {
                    break state;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("publication did not report its signing failure");
        let retained = failed.event().clone();
        assert_eq!(retained.sig, Signature::from_byte_array([0; 64]));
        let restricted = fava.scoped(Scope {
            sources: Sources {
                relays: Some(false),
                cache: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([relay()]))),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert_eq!(
            restricted.query(&[Filter::new().id(retained.id)]).unwrap()[0].event(),
            &retained
        );
        for record in [
            next_level_event(&mut watch, retained.id, retained.id).await,
            next_level_event(&mut subscription, retained.id, retained.id).await,
        ] {
            assert_eq!(record.event(), &retained);
        }

        let barrier = EventBuilder::new(Kind::TextNote, "after signing failure")
            .finalize(&keys)
            .unwrap();
        fava.accept(barrier.clone()).unwrap();
        for record in [
            next_level_event(&mut watch, barrier.id, retained.id).await,
            next_level_event(&mut subscription, barrier.id, retained.id).await,
        ] {
            assert_eq!(record.event().id, barrier.id);
        }
        assert_eq!(
            fava.query(&[Filter::new().id(retained.id)]).unwrap()[0].event(),
            &retained
        );
        assert!(watch.live().snapshot().events.contains_key(&retained.id));
        assert!(
            subscription
                .live()
                .snapshot()
                .events
                .contains_key(&retained.id)
        );
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn terminal_delivery_remains_visible_through_watch_and_subscribe() {
        let (fava, mut control) = app();
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "terminal delivery")
            .finalize(&keys)
            .unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter).unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(event.clone())
            .unwrap();
        let mut connection = connect(&mut control).await;
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));
        for record in [
            next_level_event(&mut watch, event.id, event.id).await,
            next_level_event(&mut subscription, event.id, event.id).await,
        ] {
            assert_eq!(record.event(), &event);
        }

        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        answer_is(
            &publication,
            Sent::Accepted {
                message: "stored".into(),
            },
        )
        .await;
        assert!(publication.current().unwrap().is_terminal());

        let barrier = EventBuilder::new(Kind::TextNote, "after terminal delivery")
            .finalize(&keys)
            .unwrap();
        fava.accept(barrier.clone()).unwrap();
        for record in [
            next_level_event(&mut watch, barrier.id, event.id).await,
            next_level_event(&mut subscription, barrier.id, event.id).await,
        ] {
            assert_eq!(record.event().id, barrier.id);
        }
        assert_eq!(
            fava.query(&[Filter::new().id(event.id)]).unwrap()[0].event(),
            &event
        );
        assert!(watch.live().snapshot().events.contains_key(&event.id));
        assert!(
            subscription
                .live()
                .snapshot()
                .events
                .contains_key(&event.id)
        );
        fava.shutdown().await;
    }

    async fn answer_is(publication: &Publication, answer: Sent) {
        tokio::time::timeout(BOUND, async {
            loop {
                if publication
                    .current()
                    .unwrap()
                    .answers()
                    .any(|(_, actual)| actual == &answer)
                {
                    break;
                }
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("the delivery never reached the expected state");
    }

    #[tokio::test]
    async fn stopping_a_publication_keeps_its_event_visible_and_ignores_a_late_answer() {
        let (fava, mut control) = app();
        let relay = relay();
        let event = EventBuilder::new(Kind::TextNote, "stop one publication")
            .finalize(&Keys::generate())
            .unwrap();
        let sibling_event = EventBuilder::new(Kind::TextNote, "keep one publication")
            .finalize(&Keys::generate())
            .unwrap();
        let publisher = fava.scoped(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let publication = publisher.publish(event.clone()).unwrap();
        let sibling = publisher.publish(sibling_event.clone()).unwrap();
        let mut connection = connect(&mut control).await;
        let written = [
            written(&mut connection).await,
            written(&mut connection).await,
        ];
        assert!(written.contains(&OutboundFrame::Event {
            event: event.clone()
        }));
        assert!(written.contains(&OutboundFrame::Event {
            event: sibling_event.clone()
        }));

        publication.stop().unwrap();
        let state = publication.current().unwrap();
        assert!(state.is_terminal());
        assert_eq!(state.event(), &event);
        assert_eq!(state.destinations().collect::<Vec<_>>(), vec![&relay]);
        assert!(state.answers().next().is_none());
        assert_eq!(
            fava.query(&[Filter::new().id(event.id)])
                .unwrap()
                .first()
                .map(|record| record.event().id),
            Some(event.id)
        );

        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("late".into()),
            }))
            .await
            .unwrap();
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: sibling_event.id,
                accepted: true,
                message: Some("accepted".into()),
            }))
            .await
            .unwrap();
        answer_is(
            &sibling,
            Sent::Accepted {
                message: "accepted".into(),
            },
        )
        .await;
        assert!(publication.current().unwrap().answers().next().is_none());
        let revision = fava.publications().revision();
        publication.stop().unwrap();
        assert_eq!(fava.publications().revision(), revision);
    }

    #[tokio::test]
    async fn one_relay_handle_gives_req_send_and_nip11() {
        let (fava, mut control) = app();
        let relay = fava.relays().relay(relay(), None);
        let _req = relay.req([Filter::new()]);
        let _send = tokio::spawn(
            relay.send(
                EventBuilder::new(Kind::TextNote, "handoff")
                    .finalize(&Keys::generate())
                    .unwrap(),
            ),
        );
        let _document = relay.nip11();
        let mut connection = connect(&mut control).await;
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { .. }
        ));
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Req { .. }
        ));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), control.connects.recv())
                .await
                .is_err(),
            "the REQ and the send share one connection"
        );
        assert_eq!(
            tokio::time::timeout(BOUND, control.documents.recv())
                .await
                .unwrap()
                .unwrap()
                .relay,
            relay.url().clone()
        );
    }

    #[tokio::test]
    async fn ordinary_explicit_publish_and_subscribe_need_no_relay_driver() {
        let (fava, mut control) = app();
        let subscription = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .subscribe(Request::new([Filter::new().kind(Kind::TextNote)]))
            .unwrap();
        let mut connection = connect(&mut control).await;
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected REQ");
        };
        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        let results = subscription.live();
        tokio::time::timeout(BOUND, async {
            while !results
                .snapshot()
                .relays
                .get(&relay())
                .is_some_and(|reply| reply.eosed)
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the relay's EOSE was not reported");

        let event = EventBuilder::new(Kind::TextNote, "ordinary explicit publish")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(event.clone())
            .unwrap();
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }))
            .await
            .unwrap();
        answer_is(
            &publication,
            Sent::Accepted {
                message: String::new(),
            },
        )
        .await;
        assert!(results.snapshot().events.contains_key(&event.id));
    }

    struct CountingRouter {
        calls: Arc<AtomicUsize>,
        relay: RelayUrl,
    }

    impl Router for CountingRouter {
        fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Box::new(Fixed(Destination {
                relay: self.relay.clone(),
                filters: Vec::new(),
                covers: BTreeSet::new(),
            }))
        }
    }

    struct Fixed(Destination);

    impl RouterWork for Fixed {
        fn routes(&self, _: &[Destination]) -> RouterObservation {
            RouterObservation {
                destinations: vec![self.0.clone()],
                finished: true,
            }
        }
    }

    #[tokio::test]
    async fn watch_ignores_default_route_and_relay_demand() {
        let calls = Arc::new(AtomicUsize::new(0));
        let routed: RelayUrl = "wss://routed-watch.example".parse().unwrap();
        let explicit: RelayUrl = "wss://explicit-watch.example".parse().unwrap();
        let (fava, mut control) = app();
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: routed,
            })
        });
        fava.apply(Scope {
            sources: Sources {
                relays: Some(true),
                on_relays: Some(BTreeSet::from([explicit])),
                ..Sources::default()
            },
            ..Scope::default()
        });

        let note = EventBuilder::new(Kind::TextNote, "local watch")
            .finalize(&Keys::generate())
            .unwrap();
        let watch = fava.watch(Filter::new().id(note.id)).unwrap();
        tokio::task::yield_now().await;
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(control.connects.try_recv().is_err());

        fava.accept(note.clone()).unwrap();
        tokio::time::timeout(BOUND, async {
            while !watch.live().snapshot().events.contains_key(&note.id) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert!(control.connects.try_recv().is_err());
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn scoped_publication_resolves_explicit_routed_exclusive_and_refuses_disabled_relay_work()
    {
        let calls = Arc::new(AtomicUsize::new(0));
        let explicit: RelayUrl = "wss://explicit.example".parse().unwrap();
        let routed: RelayUrl = "wss://routed.example".parse().unwrap();
        let exclusive: RelayUrl = "wss://exclusive-only.example".parse().unwrap();
        let outside: RelayUrl = "wss://outside-exclusive.example".parse().unwrap();
        let (fava, _control) = app();

        let publish = |scope: Scope, content: &str| {
            let event = EventBuilder::new(Kind::TextNote, content)
                .finalize(&Keys::generate())
                .unwrap();
            fava.scoped(scope).publish(event).unwrap()
        };
        let destinations = |publication: &Publication| {
            publication
                .current()
                .unwrap()
                .destinations()
                .cloned()
                .collect::<BTreeSet<_>>()
        };

        let explicit_only = publish(
            Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([explicit.clone()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            },
            "explicit",
        );
        assert_eq!(
            destinations(&explicit_only),
            BTreeSet::from([explicit.clone()])
        );
        assert!(!explicit_only.current().unwrap().routing());

        let augmented = publish(
            Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([explicit.clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            },
            "augmented",
        );
        assert_eq!(destinations(&augmented), BTreeSet::from([explicit.clone()]));
        assert!(augmented.current().unwrap().routing());

        let routed_empty = publish(
            Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::new()),
                    ..Sources::default()
                },
                ..Scope::default()
            },
            "routed empty",
        );
        assert!(destinations(&routed_empty).is_empty());
        assert!(routed_empty.current().unwrap().routing());
        let routed_event = routed_empty.current().unwrap().event().clone();
        let routed_reader = fava.scoped(Scope {
            sources: Sources {
                cache: Some(false),
                relays: Some(false),
                exclusive_relays: Update::set(Some(BTreeSet::from([routed.clone()]))),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let mut waiting = routed_reader
            .watch(Filter::new().id(routed_event.id))
            .unwrap();
        assert!(waiting.live().snapshot().events.is_empty());

        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: routed.clone(),
            })
        });
        for publication in [&augmented, &routed_empty] {
            tokio::time::timeout(BOUND, async {
                while !destinations(publication).contains(&routed) {
                    assert!(publication.changed().await);
                }
            })
            .await
            .expect("routed publication did not acquire the later destination");
        }
        assert_eq!(
            destinations(&augmented),
            BTreeSet::from([explicit.clone(), routed.clone()])
        );
        assert_eq!(
            destinations(&routed_empty),
            BTreeSet::from([routed.clone()])
        );
        let record = next_level_event(&mut waiting, routed_event.id, routed_event.id).await;
        assert_eq!(record.sources(), &BTreeSet::from([Source::Local]));
        let fresh = routed_reader
            .query(&[Filter::new()
                .id(routed_event.id)
                .author(routed_event.pubkey)])
            .unwrap();
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0], record);

        let exclusive_only = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([explicit.clone(), outside.clone()])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([
                        explicit.clone(),
                        exclusive.clone(),
                    ]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(
                EventBuilder::new(Kind::TextNote, "exclusive")
                    .finalize(&Keys::generate())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            destinations(&exclusive_only),
            BTreeSet::from([explicit, exclusive.clone()])
        );
        assert!(!exclusive_only.current().unwrap().routing());

        let no_overlap = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([outside])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([exclusive.clone()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(
                EventBuilder::new(Kind::TextNote, "no overlap")
                    .finalize(&Keys::generate())
                    .unwrap(),
            );
        assert_eq!(
            destinations(&no_overlap.unwrap()),
            BTreeSet::from([exclusive])
        );

        let disabled_calls = Arc::new(AtomicUsize::new(0));
        let (disabled_fava, _disabled_control) = app();
        let disabled_fava = disabled_fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&disabled_calls),
                relay: routed,
            })
        });
        let disabled = disabled_fava
            .scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    on_relays: Some(BTreeSet::from(["wss://ignored.example".parse().unwrap()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(
                EventBuilder::new(Kind::TextNote, "disabled")
                    .finalize(&Keys::generate())
                    .unwrap(),
            );
        assert!(matches!(disabled, Err(PublishError::NoDeliveryPath)));
        assert_eq!(disabled_calls.load(Ordering::SeqCst), 0);
        assert_eq!(disabled_fava.publications().publications().count(), 0);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn on_relays_sends_before_and_alongside_incremental_router_destinations() {
        use fava_live::{Changes, Value};
        struct GrowingRouter(Value<RouterObservation>);
        struct GrowingWork(Value<RouterObservation>);
        impl Router for GrowingRouter {
            fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
                Box::new(GrowingWork(self.0.clone()))
            }
        }
        impl RouterWork for GrowingWork {
            fn changes(&self) -> Option<Changes> {
                Some(self.0.live().changes())
            }
            fn routes(&self, _: &[Destination]) -> RouterObservation {
                self.0.snapshot().as_ref().clone()
            }
        }
        let (fava, mut control) = app();
        let discovery = Value::new(RouterObservation {
            destinations: Vec::new(),
            finished: false,
        });
        let fava = fava.routers(|_| Routers::new().with(GrowingRouter(discovery.clone())));
        let a: RelayUrl = "wss://explicit-first.example".parse().unwrap();
        let b: RelayUrl = "wss://discovered-later.example".parse().unwrap();
        let event = EventBuilder::new(Kind::TextNote, "incremental explicit plus router")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([a.clone()])),
                    ..Default::default()
                },
                ..Default::default()
            })
            .publish(event.clone())
            .unwrap();
        let first = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.relay, a);
        let mut first = first.succeed();
        assert!(
            matches!(written(&mut first).await, OutboundFrame::Event { event: written } if written == event)
        );
        assert!(publication.current().unwrap().routing());
        assert_eq!(
            publication
                .current()
                .unwrap()
                .destinations()
                .cloned()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([a.clone()])
        );
        discovery
            .set(RouterObservation {
                destinations: vec![Destination {
                    relay: b.clone(),
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }],
                finished: false,
            })
            .unwrap();
        let later = tokio::time::timeout(BOUND, control.connects.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(later.relay, b);
        let mut later = later.succeed();
        assert!(
            matches!(written(&mut later).await, OutboundFrame::Event { event: written } if written == event)
        );
        let state = publication.current().unwrap();
        assert!(state.routing());
        assert_eq!(
            state.destinations().cloned().collect::<BTreeSet<_>>(),
            BTreeSet::from([a, b.clone()])
        );
        discovery
            .set(RouterObservation {
                destinations: vec![Destination {
                    relay: b,
                    filters: Vec::new(),
                    covers: BTreeSet::new(),
                }],
                finished: true,
            })
            .unwrap();
        tokio::time::timeout(BOUND, async {
            while publication.current().unwrap().routing() {
                assert!(publication.changed().await);
            }
        })
        .await
        .expect("discovery did not close");
        assert!(
            !publication.current().unwrap().is_terminal(),
            "discovery completion is not unanswered delivery completion"
        );
        fava.shutdown().await;
    }

    #[tokio::test]
    async fn explicit_publication_bypasses_routing_and_empty_selection_is_refused() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (fava, _control) = app();
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://implicit.example".parse().unwrap(),
            })
        });

        let explicit: RelayUrl = "wss://explicit.example".parse().unwrap();
        let event = EventBuilder::new(Kind::TextNote, "explicit bypass")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([explicit.clone()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(event.clone())
            .unwrap();
        assert!(publication.route().is_none());
        assert_eq!(
            publication
                .current()
                .unwrap()
                .destinations()
                .next()
                .unwrap(),
            &explicit
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let empty = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::new())),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .publish(event);
        assert!(matches!(empty, Err(PublishError::NoDeliveryPath)));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn ordinary_publish_uses_applied_delivery_path_defaults() {
        let calls = Arc::new(AtomicUsize::new(0));
        let (fava, _control) = app();
        let fava = fava.routers(|_| {
            Routers::new().with(CountingRouter {
                calls: Arc::clone(&calls),
                relay: "wss://implicit.example".parse().unwrap(),
            })
        });
        let event = || {
            EventBuilder::new(Kind::TextNote, "ordinary publish")
                .finalize(&Keys::generate())
                .unwrap()
        };

        fava.apply(Scope {
            sources: Sources {
                relays: Some(false),
                on_relays: Some(BTreeSet::from(["wss://ignored.example".parse().unwrap()])),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let before = fava.publications().publications().count();
        assert!(matches!(
            fava.publish(event()),
            Err(PublishError::NoDeliveryPath)
        ));
        assert_eq!(fava.publications().publications().count(), before);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        fava.apply(Scope {
            sources: Sources {
                relays: Some(true),
                exclusive_relays: Update::set(Some(BTreeSet::new())),
                ..Sources::default()
            },
            ..Scope::default()
        });
        assert!(matches!(
            fava.publish(event()),
            Err(PublishError::NoDeliveryPath)
        ));
        assert_eq!(fava.publications().publications().count(), before);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        fava.apply(Scope {
            sources: Sources {
                relays: Some(true),
                on_relays: Some(BTreeSet::new()),
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        });
        let publication = fava.publish(event()).unwrap();
        // The counting router finishes at once, so the destination set is closed.
        let state = publication.current().unwrap();
        assert!(!state.routing());
        assert_eq!(
            state.destinations().collect::<Vec<_>>(),
            vec![&"wss://implicit.example".parse::<RelayUrl>().unwrap()]
        );
        assert_eq!(fava.publications().publications().count(), before + 1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_relays_answer_finishes_a_delivery_and_releases_its_connection() {
        for accepted in [true, false] {
            let (fava, mut control) = app();
            let event = EventBuilder::new(Kind::TextNote, "ordinary relay result")
                .finalize(&Keys::generate())
                .unwrap();
            let publication = fava
                .scoped(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([relay()])),
                        ..Sources::default()
                    },
                    ..Scope::default()
                })
                .publish(event.clone())
                .unwrap();
            let mut connection = connect(&mut control).await;
            assert!(matches!(
                written(&mut connection).await,
                OutboundFrame::Event { event: written } if written.id == event.id
            ));
            connection
                .incoming
                .send(Ok(InboundFrame::Ok {
                    event_id: event.id,
                    accepted,
                    message: Some("ordinary response".into()),
                }))
                .await
                .unwrap();
            let message = "ordinary response".to_string();
            let expected = if accepted {
                Sent::Accepted { message }
            } else {
                Sent::Refused { message }
            };
            answer_is(&publication, expected).await;
            tokio::time::timeout(BOUND, &mut connection.closed)
                .await
                .expect("a finished send kept its connection")
                .unwrap();
            assert!(
                control.connects.try_recv().is_err(),
                "finished sends do not repeat"
            );
            fava.shutdown().await;
        }
    }
}
