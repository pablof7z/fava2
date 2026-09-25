//! Thin production assembly for autonomous Fava domain owners.

use std::collections::BTreeSet;
use std::future::Future;
use std::sync::{Arc, Mutex};

use fava_accounts::{AccountError, Accounts, AccountsSnapshot, SignError, Signer};
use fava_event_store::EventStoreError;
use fava_events::Events;
use fava_publications::{Publication, PublicationId, PublicationStore, Publications, PublishError};
use fava_relay::{AuthenticationPolicy, AuthenticationSigner, BoxFuture, Transport};
use fava_routing::{Routers, Routing};
use fava_subscriptions::{SubscribeOptions, Subscriptions};
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{Event, EventBuilder, Filter, Kind, PublicKey, RelayUrl, Tag};

pub use fava_events::{AcceptError, EventRecord, Source};
pub use fava_publications::{EventInput, PublishOptions};
pub use fava_relay::{Count, Relay, RelayDocument, Req, ReqState, Sent};
pub use fava_relay_pools::RelayPool;
pub use fava_scope::{ResolvedScope, Scope, ScopeError, Sources, Update};
pub use fava_subscriptions::{
    Item, LiveFilter, RelayReply, RelayStatus, Request, Results, SubscribeError, Subscription,
};

/// Assembly and delegation only; each domain owner retains its own truth.
///
/// Contextual operation choices are expressed only through [`Fava::scoped`].
///
/// ```compile_fail
/// # use fava::Fava;
/// # use fava_publications::PublicationStore;
/// # use nostr::prelude::PublicKey;
/// fn removed_account_shorthand<P: PublicationStore>(fava: &Fava<P>, account: PublicKey) {
///     let _ = fava.with_account(account);
/// }
/// ```
#[derive(Clone)]
pub struct Fava<P: PublicationStore> {
    accounts: Accounts,
    events: Events,
    subscriptions: Subscriptions,
    publications: Publications<P>,
    relays: RelayPool,
    routing: Routing,
    defaults: Arc<Mutex<ResolvedScope>>,
}

struct AccountAuthenticationSigner(Accounts);

impl AuthenticationSigner for AccountAuthenticationSigner {
    fn sign(
        &self,
        account: PublicKey,
        relay: RelayUrl,
        challenge: String,
    ) -> BoxFuture<Result<Event, String>> {
        let accounts = self.0.clone();
        Box::pin(async move {
            let builder = EventBuilder::new(Kind::from(22242), "")
                .tag(Tag::parse(["relay", relay.as_str()]).map_err(|error| error.to_string())?)
                .tag(
                    Tag::parse(["challenge", challenge.as_str()])
                        .map_err(|error| error.to_string())?,
                );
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

impl<P: PublicationStore> Fava<P> {
    /// Production assembly with the WebSocket/NIP-11 adapter and declining
    /// authentication policy. No application relay driver is required.
    pub fn new(accounts: Accounts, events: Events, publications: Publications<P>) -> Self {
        let transport: Arc<dyn Transport> = Arc::new(WebSocketTransport::new());
        let relay_events = events.clone();
        let relays =
            RelayPool::new(move |url| Relay::new(url, transport.clone(), relay_events.clone()));
        Self::assemble(accounts, events, publications, relays)
    }

    /// Assembly seam used by platform transports and deterministic fixtures.
    pub fn with_transport_and_authentication(
        accounts: Accounts,
        events: Events,
        publications: Publications<P>,
        transport: Arc<dyn Transport>,
        policy: Arc<dyn AuthenticationPolicy>,
    ) -> Self {
        let relay_events = events.clone();
        let signer: Arc<dyn AuthenticationSigner> =
            Arc::new(AccountAuthenticationSigner(accounts.clone()));
        let relays = RelayPool::new(move |url| {
            Relay::with_authentication(
                url,
                transport.clone(),
                relay_events.clone(),
                policy.clone(),
                signer.clone(),
            )
        });
        Self::assemble(accounts, events, publications, relays)
    }

    fn assemble(
        accounts: Accounts,
        events: Events,
        publications: Publications<P>,
        relays: RelayPool,
    ) -> Self {
        let routing = Routing::new();
        let subscriptions = Subscriptions::new(events.clone(), publications.clone())
            .with_relays(Some(routing.clone()), relays.clone());
        publications.install_relays(relays.clone());
        publications.install_routing(routing.clone());
        Self {
            accounts,
            events,
            subscriptions,
            publications,
            relays,
            routing,
            defaults: Arc::new(Mutex::new(ResolvedScope::default())),
        }
    }

    /// Atomically merges a partial operation context into the shared defaults.
    pub fn apply(&self, scope: Scope) -> Result<(), ScopeError> {
        self.defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .apply(&scope)
    }

    /// Snapshots the shared defaults and applies one independent local scope.
    pub fn scoped(&self, scope: Scope) -> Result<FavaHandle<P>, ScopeError> {
        let mut resolved = {
            self.defaults
                .lock()
                .expect("Fava defaults lock poisoned")
                .clone()
        };
        resolved.apply(&scope)?;
        Ok(self.handle(resolved))
    }

    fn default_handle(&self) -> FavaHandle<P> {
        let resolved = self
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .clone();
        self.handle(resolved)
    }

    fn handle(&self, scope: ResolvedScope) -> FavaHandle<P> {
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
        self.routing
            .install(routers)
            .expect("a Fava being built installs its routers once");
        self
    }

    pub fn accounts(&self) -> Accounts {
        self.accounts.clone()
    }
    pub fn log_in(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        let account = self.accounts.add_signer(signer)?;
        self.accounts.select_account(account)?;
        Ok(account)
    }
    pub fn switch_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.select_account(account)
    }
    pub fn log_out(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.remove_account(account)
    }
    pub fn current_account(&self) -> Option<PublicKey> {
        self.accounts.current_account()
    }
    pub fn account_state(&self) -> Arc<AccountsSnapshot> {
        self.accounts.snapshot()
    }
    pub fn add_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.add_account(account)
    }
    pub fn add_signer(&self, signer: Arc<dyn Signer>) -> Result<PublicKey, AccountError> {
        self.accounts.add_signer(signer)
    }
    pub fn replace_signer(&self, signer: Arc<dyn Signer>) -> Result<(), AccountError> {
        self.accounts.replace_signer(signer)
    }
    pub fn remove_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.remove_account(account)
    }
    pub fn select_account(&self, account: PublicKey) -> Result<(), AccountError> {
        self.accounts.select_account(account)
    }
    pub fn clear_current_account(&self) {
        self.accounts.clear_current_account();
    }
    pub fn can_sign_as(&self, account: PublicKey) -> bool {
        self.accounts.can_sign_as(account)
    }
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.default_handle().sign(event)
    }
    pub fn publish(&self, event: impl Into<EventInput>) -> Result<Publication<P>, PublishError> {
        self.default_handle().publish(event)
    }
    pub fn publications(&self) -> Publications<P> {
        self.publications.clone()
    }
    pub fn publication(&self, id: PublicationId) -> Option<Publication<P>> {
        self.publications
            .current()
            .publication(id)
            .map(|_| self.publications.publication(id))
    }
    /// Accepts an event as originating from this application.
    pub fn accept(&self, event: Event) -> Result<(), AcceptError> {
        self.events
            .accept([event], Source::Local)
            .into_iter()
            .next()
            .expect("one delivery has one result")
    }
    /// Watches the current event level without opening routes or relay work.
    pub fn watch(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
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
    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.default_handle().subscribe(request)
    }
    /// Stops admission synchronously. Await the owned future for all assembly
    /// and domain tasks, including started blocking jobs, to release resources.
    /// A Fava that is never shut down keeps its store and connections alive.
    /// Drop independently retained owner/store/Publication handles before
    /// reopening storage; immutable snapshots may remain readable throughout.
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static + use<P> {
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

/// A cloneable snapshot of Fava's operation context.
///
/// A handle can perform operations but cannot mutate Fava's shared defaults.
///
/// ```compile_fail
/// # use fava::{FavaHandle, Scope};
/// # use fava_publications::PublicationStore;
/// fn handles_do_not_apply_defaults<P: PublicationStore>(handle: &FavaHandle<P>) {
///     handle.apply(Scope::default());
/// }
/// ```
///
/// Publication input carries only an event, not relay selection:
///
/// ```compile_fail
/// use std::collections::BTreeSet;
/// use fava::EventInput;
/// use nostr::prelude::{EventBuilder, Kind, RelayUrl};
///
/// let builder = EventBuilder::new(Kind::TextNote, "relay-free");
/// let relays = BTreeSet::<RelayUrl>::new();
/// let _ = EventInput::Builder(builder, relays);
/// ```
#[derive(Clone)]
pub struct FavaHandle<P: PublicationStore> {
    accounts: Accounts,
    subscriptions: Subscriptions,
    publications: Publications<P>,
    scope: ResolvedScope,
}

impl<P: PublicationStore> FavaHandle<P> {
    pub fn sign(&self, event: EventBuilder) -> Result<Event, SignError> {
        self.accounts.sign(event, self.scope.account())
    }

    pub fn publish(&self, event: impl Into<EventInput>) -> Result<Publication<P>, PublishError> {
        self.publications.publish(
            event,
            PublishOptions {
                relay_work: self.scope.relays(),
                on_relays: self.scope.on_relays().clone(),
                routing: self.scope.routing(),
                account: self.scope.account(),
            },
        )
    }

    pub fn query(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, EventStoreError> {
        self.subscriptions
            .query(filters, self.subscription_options())
    }

    pub fn count(&self, filters: &[Filter]) -> Result<u64, EventStoreError> {
        self.subscriptions
            .count(filters, self.subscription_options())
    }

    pub fn watch(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.subscriptions
            .watch_with(request, self.subscription_options())
    }

    pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError> {
        self.subscriptions
            .subscribe_with(request, self.subscription_options())
    }

    fn subscription_options(&self) -> SubscribeOptions {
        SubscribeOptions {
            relay_work: self.scope.relays(),
            on_relays: self.scope.on_relays().clone(),
            routing: self.scope.routing(),
            include_history: self.scope.cache(),
            sources: relay_sources(self.scope.exclusive_relays()),
            account: self.scope.account(),
        }
    }
}

fn relay_sources(relays: Option<&BTreeSet<RelayUrl>>) -> Option<BTreeSet<Source>> {
    relays.map(|relays| relays.iter().cloned().map(Source::Relay).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_accounts::{SignerAvailability, SignerError};
    use fava_event_store_sqlite::SqliteEventStore;
    use fava_publications::{
        MemoryPublicationStore, PublicationStore, PublicationStoreState, StoreCommit, StoreFailure,
    };
    use fava_relay::{
        AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture, Decline,
        InboundFrame, OutboundFrame, Sent,
        channel_transport::{ChannelConnection, ChannelTransport, Control},
    };
    use fava_routing::{Destination, RouteRequest, Router, RouterWork};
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

    type App<P = MemoryPublicationStore> = Fava<P>;

    fn event_owner() -> Events {
        let path = std::env::temp_dir().join(format!(
            "fava-unit-{}-{}.db",
            std::process::id(),
            NEXT_EVENT_STORE.fetch_add(1, Ordering::Relaxed)
        ));
        Events::new(
            SqliteEventStore::<fava_event_model::SystemClock>::create(path, Default::default())
                .unwrap(),
        )
    }

    fn app_with<P: PublicationStore>(store: P) -> (App<P>, Control) {
        let accounts = Accounts::new();
        let events = event_owner();
        let publications = Publications::new(store, accounts.clone(), events.clone()).unwrap();
        let (transport, control) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(Decline),
        );
        (fava, control)
    }

    fn app() -> (App, Control) {
        app_with(MemoryPublicationStore::new())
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
        let accounts = Accounts::new();
        let alice = Keys::generate();
        let bob = Keys::generate();
        accounts
            .add_signer(Arc::new(LocalSigner::new(alice.clone())))
            .unwrap();
        accounts
            .add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        let events = event_owner();
        let publications = Publications::new(
            MemoryPublicationStore::new(),
            accounts.clone(),
            events.clone(),
        )
        .unwrap();
        let (transport, mut control) = ChannelTransport::new();
        let fava = Fava::with_transport_and_authentication(
            accounts,
            events,
            publications,
            transport,
            Arc::new(AllowRequired),
        );
        let scoped = |account| {
            fava.scoped(Scope {
                account: Update::set(Some(account)),
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
            })
            .unwrap()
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
            .unwrap()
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
            .unwrap()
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
        let restricted = fava
            .scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    on_relays: Some(BTreeSet::from([relay()])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                    cache: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
        let records = restricted.query(std::slice::from_ref(&filter)).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].event().id, from_allowed.id);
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
                .collect::<Vec<_>>(),
            [from_allowed.id]
        );

        let future_only = fava
            .scoped(Scope {
                sources: Sources {
                    relays: Some(false),
                    exclusive_relays: Update::set(Some(BTreeSet::from([allowed.clone()]))),
                    cache: Some(false),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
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
    async fn subscription_demand_relays_and_admitted_relays_are_independent() {
        let (fava, _control) = app();
        let asked: RelayUrl = "wss://asked.example".parse().unwrap();
        let admitted: RelayUrl = "wss://admitted.example".parse().unwrap();
        let filter = Filter::new().kind(Kind::TextNote);
        let subscription = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([asked.clone()])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([admitted.clone()]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .subscribe(filter)
            .unwrap();
        tokio::task::yield_now().await;
        assert_eq!(
            subscription
                .live()
                .snapshot()
                .relays
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            BTreeSet::from([asked.clone()])
        );

        let rejected = EventBuilder::new(Kind::TextNote, "asked but not admitted")
            .finalize(&Keys::generate())
            .unwrap();
        let accepted = EventBuilder::new(Kind::TextNote, "admitted but not asked")
            .finalize(&Keys::generate())
            .unwrap();
        fava.events.accept([rejected.clone()], Source::Relay(asked));
        fava.events
            .accept([accepted.clone()], Source::Relay(admitted));
        let results = subscription.live().snapshot();
        assert!(!results.events.contains_key(&rejected.id));
        assert!(results.events.contains_key(&accepted.id));
    }

    #[test]
    fn defaults_are_shared_while_handles_keep_independent_snapshots() {
        let (fava, _control) = app();
        let clone = fava.clone();
        let before = fava.scoped(Scope::default()).unwrap();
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
                })
                .unwrap();
            })
        };
        let right = std::thread::spawn(move || {
            clone
                .apply(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::from([first, second])),
                        routing: Some(true),
                        ..Sources::default()
                    },
                    ..Scope::default()
                })
                .unwrap();
        });
        left.join().unwrap();
        right.join().unwrap();

        let after = fava.scoped(Scope::default()).unwrap();
        assert!(before.scope.cache());
        assert!(before.scope.on_relays().is_empty());
        assert!(!after.scope.cache());
        assert_eq!(after.scope.on_relays().len(), 2);
        assert!(after.scope.routing());
    }

    #[test]
    fn scoped_rejects_direct_and_inherited_exclusive_routing_conflicts() {
        let (fava, _control) = app();
        let exclusive = BTreeSet::from([relay()]);

        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(exclusive.clone())),
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            }),
            Err(ScopeError::ExclusiveRelaysWithRouting)
        ));

        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(exclusive)),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            }),
            Err(ScopeError::ExclusiveRelaysWithRouting)
        ));
    }

    #[test]
    fn rejected_apply_preserves_complete_shared_defaults_across_clones() {
        let (fava, _control) = app();
        let clone = fava.clone();
        let alice = Keys::generate().public_key();
        let bob = Keys::generate().public_key();
        let exclusive = BTreeSet::from([relay()]);

        fava.apply(Scope {
            account: Update::set(Some(alice)),
            sources: Sources {
                on_relays: Some(exclusive.clone()),
                exclusive_relays: Update::set(Some(exclusive)),
                ..Sources::default()
            },
        })
        .unwrap();
        let before = fava.scoped(Scope::default()).unwrap().scope;

        assert_eq!(
            clone.apply(Scope {
                account: Update::set(Some(bob)),
                sources: Sources {
                    relays: Some(false),
                    on_relays: Some(BTreeSet::from(
                        ["wss://different.example".parse().unwrap(),]
                    )),
                    cache: Some(false),
                    routing: Some(true),
                    ..Sources::default()
                },
            }),
            Err(ScopeError::ExclusiveRelaysWithRouting)
        );

        assert_eq!(fava.scoped(Scope::default()).unwrap().scope, before);
        assert_eq!(clone.scoped(Scope::default()).unwrap().scope, before);
    }

    #[test]
    fn applied_exclusive_clear_retains_normalized_default_values() {
        let (fava, _control) = app();
        let relays = BTreeSet::from([relay()]);

        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(None),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();

        let snapshot = fava.scoped(Scope::default()).unwrap();
        assert_eq!(snapshot.scope.exclusive_relays(), None);
        assert_eq!(snapshot.scope.on_relays(), &relays);
        assert!(!snapshot.scope.routing());
    }

    #[test]
    fn scoped_clear_is_local_and_explicit_values_reset_the_snapshot() {
        let (fava, _control) = app();
        let relays = BTreeSet::from([relay()]);
        fava.apply(Scope {
            sources: Sources {
                exclusive_relays: Update::set(Some(relays.clone())),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        let before = fava.scoped(Scope::default()).unwrap();

        let cleared = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(None),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
        assert_eq!(cleared.scope.exclusive_relays(), None);
        assert_eq!(cleared.scope.on_relays(), &relays);
        assert!(!cleared.scope.routing());

        let reset = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::new()),
                    exclusive_relays: Update::set(None),
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
        assert_eq!(reset.scope.exclusive_relays(), None);
        assert!(reset.scope.on_relays().is_empty());
        assert!(reset.scope.routing());

        let shared = fava.scoped(Scope::default()).unwrap();
        for snapshot in [&before, &shared] {
            assert_eq!(snapshot.scope.exclusive_relays(), Some(&relays));
            assert_eq!(snapshot.scope.on_relays(), &relays);
            assert!(!snapshot.scope.routing());
        }
    }

    #[test]
    fn scoped_account_signing_does_not_change_the_current_account() {
        let (fava, _control) = app();
        let alice = Keys::generate();
        let bob = Keys::generate();
        fava.add_signer(Arc::new(LocalSigner::new(alice.clone())))
            .unwrap();
        fava.add_signer(Arc::new(LocalSigner::new(bob.clone())))
            .unwrap();
        fava.select_account(alice.public_key()).unwrap();

        let bob_handle = fava
            .scoped(Scope {
                account: Update::set(Some(bob.public_key())),
                ..Scope::default()
            })
            .unwrap();
        let signed = bob_handle
            .sign(EventBuilder::new(Kind::TextNote, "as bob"))
            .unwrap();

        assert_eq!(signed.pubkey, bob.public_key());
        assert_eq!(fava.current_account(), Some(alice.public_key()));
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
        fava.add_account(keys.public_key()).unwrap();
        fava.select_account(keys.public_key()).unwrap();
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
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(relay_disabled.clone()),
            Err(PublishError::NoDeliveryPath { .. })
        ));
        let unrouted_empty = EventBuilder::new(Kind::TextNote, "unrouted empty")
            .finalize(&keys)
            .unwrap();
        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::new()),
                    routing: Some(false),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(unrouted_empty.clone()),
            Err(PublishError::NoDeliveryPath { .. })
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
            while !accepted_watch.current().contains_key(&event.id) {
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
        fava.add_signer(Arc::new(UnavailableSigner(keys.clone())))
            .unwrap();
        fava.select_account(keys.public_key()).unwrap();
        let relay = fava.relays().relay(relay());
        let _connection_demand = relay.connect();
        let mut connection = connect(&mut control).await;
        let handle = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay.url().clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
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
                .query(std::slice::from_ref(&filter), None)
                .unwrap()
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
                .query(std::slice::from_ref(&filter), None)
                .unwrap()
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
        fava.add_signer(Arc::new(FailingSigner(keys.clone())))
            .unwrap();
        fava.select_account(keys.public_key()).unwrap();
        let filter = Filter::new().kind(Kind::TextNote).author(keys.public_key());
        let mut watch = fava.watch(filter.clone()).unwrap();
        let mut subscription = fava.subscribe(filter.clone()).unwrap();

        let publication = fava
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
                    on_relays: Some(BTreeSet::from([relay()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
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

    /// Whether the publication owner stopped after a store failure: a call
    /// that needs a write returns the error.
    fn owner_failed<P: PublicationStore>(publications: &Publications<P>) -> bool {
        let probe = EventBuilder::new(Kind::TextNote, "probe")
            .finalize(&Keys::generate())
            .unwrap();
        matches!(
            publications.publish(probe, PublishOptions::default()),
            Err(PublishError::Failed { .. })
        )
    }

    async fn answer_is(publication: &Publication<impl PublicationStore>, answer: Sent) {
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
        let publisher = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay.clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap();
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
        let revision = fava.publications().current().revision();
        publication.stop().unwrap();
        assert_eq!(fava.publications().current().revision(), revision);
    }

    #[tokio::test]
    async fn one_relay_handle_gives_req_send_and_nip11() {
        let (fava, mut control) = app();
        let relay = fava.relays().relay(relay());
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
            .unwrap()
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
                .is_some_and(|reply| reply.status == RelayStatus::Eosed)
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
            .unwrap()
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
        fn routes(&self, _: &[Destination]) -> Vec<Destination> {
            vec![self.0.clone()]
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
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();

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
            fava.scoped(scope).unwrap().publish(event).unwrap()
        };
        let destinations = |publication: &Publication<MemoryPublicationStore>| {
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
                    on_relays: Some(BTreeSet::from([explicit.clone()])),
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
                    routing: Some(true),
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
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            },
            "routed empty",
        );
        assert!(destinations(&routed_empty).is_empty());
        assert!(routed_empty.current().unwrap().routing());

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

        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([explicit.clone(), routed.clone()])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([explicit.clone()]))),
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            }),
            Err(ScopeError::ExclusiveRelaysWithRouting)
        ));

        let exclusive_only = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([explicit.clone(), outside.clone()])),
                    exclusive_relays: Update::set(Some(BTreeSet::from([
                        explicit.clone(),
                        exclusive,
                    ]))),
                    routing: Some(false),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(
                EventBuilder::new(Kind::TextNote, "exclusive")
                    .finalize(&Keys::generate())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(
            destinations(&exclusive_only),
            BTreeSet::from([explicit, outside])
        );
        assert!(!exclusive_only.current().unwrap().routing());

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
                    routing: Some(true),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(
                EventBuilder::new(Kind::TextNote, "disabled")
                    .finalize(&Keys::generate())
                    .unwrap(),
            );
        assert!(matches!(disabled, Err(PublishError::NoDeliveryPath { .. })));
        assert_eq!(disabled_calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            disabled_fava
                .publications()
                .current()
                .publications()
                .count(),
            0
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);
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
                    on_relays: Some(BTreeSet::from([explicit.clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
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
                    on_relays: Some(BTreeSet::new()),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(event);
        assert!(matches!(empty, Err(PublishError::NoDeliveryPath { .. })));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn ordinary_publish_uses_applied_delivery_path_defaults() {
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
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        let before = fava.publications().current().publications().count();
        assert!(matches!(
            fava.publish(event()),
            Err(PublishError::NoDeliveryPath { .. })
        ));
        assert_eq!(fava.publications().current().publications().count(), before);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        fava.apply(Scope {
            sources: Sources {
                relays: Some(true),
                on_relays: Some(BTreeSet::new()),
                routing: Some(false),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        assert!(matches!(
            fava.publish(event()),
            Err(PublishError::NoDeliveryPath { .. })
        ));
        assert_eq!(fava.publications().current().publications().count(), before);
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        fava.apply(Scope {
            sources: Sources {
                relays: Some(true),
                on_relays: Some(BTreeSet::new()),
                routing: Some(true),
                ..Sources::default()
            },
            ..Scope::default()
        })
        .unwrap();
        let publication = fava.publish(event()).unwrap();
        assert!(publication.current().unwrap().routing());
        assert_eq!(
            fava.publications().current().publications().count(),
            before + 1
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[derive(Clone)]
    struct FailThirdCommit {
        durable: MemoryPublicationStore,
        attempted: MemoryPublicationStore,
        commits: Arc<AtomicUsize>,
    }
    impl PublicationStore for FailThirdCommit {
        fn read(&self) -> Result<PublicationStoreState, StoreFailure> {
            self.durable.read()
        }
        fn commit(&self, next: PublicationStoreState) -> StoreCommit {
            if self.commits.fetch_add(1, Ordering::SeqCst) + 1 == 3 {
                assert_eq!(self.attempted.commit(next), StoreCommit::Committed);
                StoreCommit::Aborted
            } else {
                self.durable.commit(next)
            }
        }
    }

    #[tokio::test]
    async fn publication_failure_withdraws_its_send_without_stopping_an_unrelated_req() {
        let store = MemoryPublicationStore::new();
        let (fava, mut control) = app_with(store.clone());
        let relay = fava.relays().relay(relay());
        let req = relay.req([Filter::new().kind(Kind::Metadata)]);
        let mut connection = connect(&mut control).await;
        let OutboundFrame::Req {
            subscription_id, ..
        } = written(&mut connection).await
        else {
            panic!("expected REQ");
        };

        let event = EventBuilder::new(Kind::TextNote, "withdraw while waiting")
            .finalize(&Keys::generate())
            .unwrap();
        let publication = fava
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay.url().clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(event.clone())
            .unwrap();
        let id = publication.id();
        drop(publication); // UI lifetime does not withdraw the durable demand.
        assert!(matches!(
            written(&mut connection).await,
            OutboundFrame::Event { event: written } if written.id == event.id
        ));

        store.push_outcome(StoreCommit::Indeterminate(StoreFailure::new(
            "durable admission became indeterminate",
        )));
        let another = EventBuilder::new(Kind::TextNote, "failed durable admission")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            fava.scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::from([relay.url().clone()])),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .unwrap()
            .publish(another),
            Err(PublishError::Indeterminate { .. })
        ));
        let publications = fava.publications();
        assert!(owner_failed(&publications));

        connection
            .incoming
            .send(Ok(InboundFrame::Eose { subscription_id }))
            .await
            .unwrap();
        let mut live = req.state();
        let answer = tokio::time::timeout(BOUND, async {
            loop {
                let value = (*live.snapshot()).clone();
                if !matches!(value, ReqState::WaitingRelay | ReqState::Asked) {
                    return value;
                }
                if live.changed().await.is_err() {
                    return (*live.snapshot()).clone();
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(
            answer,
            ReqState::Eosed,
            "publication withdrawal stopped an unrelated REQ"
        );
        let state = publications.current();
        let publication = state.publication(id).unwrap();
        assert_eq!(publication.event().id, event.id);
        assert_eq!(publication.destinations().next(), Some(relay.url()));
        assert_eq!(publication.answer(relay.url()), None);
        assert!(control.connects.try_recv().is_err());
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
                .unwrap()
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

    #[tokio::test]
    async fn ack_survives_failed_delivery_record_without_resend_or_false_nonacceptance() {
        let store = FailThirdCommit {
            durable: MemoryPublicationStore::new(),
            attempted: MemoryPublicationStore::new(),
            commits: Arc::new(AtomicUsize::new(0)),
        };
        let attempted = store.attempted.clone();
        let commits = Arc::clone(&store.commits);
        let (fava, mut control) = app_with(store);
        let event = EventBuilder::new(Kind::TextNote, "record failure")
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
            .unwrap()
            .publish(event.clone())
            .unwrap();
        let id = publication.id();
        drop(publication); // transient observation is unrelated to durable intent
        let mut connection = connect(&mut control).await;
        written(&mut connection).await;
        connection
            .incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: None,
            }))
            .await
            .unwrap();
        let publications = fava.publications();
        let mut changes = publications.subscribe_changes();
        tokio::time::timeout(BOUND, async {
            while commits.load(Ordering::SeqCst) < 3 {
                changes.changed().await.unwrap();
            }
        })
        .await
        .expect("the delivery was never recorded");
        assert!(
            owner_failed(&publications),
            "delivery recording failure was not surfaced"
        );
        tokio::time::timeout(BOUND, &mut connection.closed)
            .await
            .expect("the answered send kept its connection")
            .unwrap();
        // Inspect the actual rejected commit through the public store/owner
        // boundary, independently of the durable state that remained Waiting.
        let attempted = Publications::new(attempted, fava.accounts(), event_owner())
            .unwrap()
            .current();
        let attempted_publication = attempted.publication(id).unwrap();
        assert_eq!(attempted_publication.event().id, event.id);
        assert_eq!(
            attempted_publication.answer(&relay()),
            Some(&Sent::Accepted {
                message: String::new()
            })
        );
        let current = publications.current();
        let durable_publication = current.publication(id).unwrap();
        assert_eq!(durable_publication.answer(&relay()), None);
        assert_eq!(durable_publication.event().id, event.id);
        assert!(
            control.connects.try_recv().is_err(),
            "failed recording started a new send"
        );
        fava.shutdown().await;
        assert_eq!(
            publications
                .current()
                .publication(id)
                .unwrap()
                .answer(&relay()),
            None,
            "shutdown leaves the failed owner's unrecorded delivery Waiting"
        );
    }
}
