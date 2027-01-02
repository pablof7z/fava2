//! Thin assembly. Domain owners retain their own state and operations.
#![doc = include_str!("../README.md")]

mod auth;
mod filter;
#[cfg(test)]
mod filter_tests;
mod latest_query;
mod live_query;
#[cfg(test)]
mod live_query_tests;
mod meet;
#[cfg(test)]
mod query_composition_tests;
mod signing;
#[cfg(test)]
mod sorted_query_tests;
#[cfg(feature = "uniffi")]
pub mod uniffi;
mod values;

use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};

pub use auth::{AcceptUserRelays, AuthContext, PreparedAuthPolicy};
use fava_encryption_store::EncryptionStore;
pub use fava_event_builder::{Encrypted, EventBuilderExt, Publishable};
use fava_event_builder::{Encryptor, EventBuilder};
pub use fava_event_store::CacheError;
use fava_event_store::EventCache;
use fava_events::FavaEvents;
use fava_live::{Input, Live, Value};
pub use fava_observations::{
    By, IncompleteReason, Items, ObservationAdmission, ObservationChange,
    ObservationChangeCallback, ObservationState, Seen,
};
use fava_observations::{FavaObservations, Observation};
pub use fava_primitives::Decrypted;
use fava_primitives::{Event, PublicKey, RelayUrl};
use fava_publications::{
    FavaPublications, PublicationId, PublicationState, PublicationStore, PublishError, StoreFailure,
};
pub use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy, Connection, Decline, RelayAuthState, ReqState,
};
use fava_relay_pools::{FavaRelayPools, FavaRelayPoolsBuilder};
use fava_routing::{FavaRouting, Router, Routers};
use fava_scope::Scope;
pub use fava_scope::Session;
pub use fava_signer::{EncryptionError, SignError, Signer, SignerError};
pub use fava_subscriptions::{Backfill, RelayRequest};
use fava_subscriptions::{FavaSubscriptions, Hooks, SubscribeInput};
pub use filter::{Filter, snapshot};
pub use latest_query::{LatestQuery, LatestSubscription, RelayReadError};
use live_query::{Config, NestedQueries};
pub use live_query::{
    LiveQuery, SortedQuery, StartedSubscriptionSet, SubscriptionSet, ValueSubscription,
};
pub use signing::{Signing, SigningStatus};
pub use values::Values;

struct Inner {
    observations: FavaObservations,
    routing: FavaRouting,
    relays: FavaRelayPools,
    subscriptions: FavaSubscriptions,
    publications: FavaPublications,
    encryption_store: Option<Arc<dyn EncryptionStore>>,
    /// The logged-in session. Changes go through `session_lock`.
    session: Value<Option<Session>>,
    /// The logged-in session's key. Set only when it changes, so it wakes only on log-in and
    /// log-out of a different key.
    current_pubkey: Value<Option<PublicKey>>,
    session_lock: Mutex<()>,
}

/// What [`SubscribeBuilder`] needs to start: `FavaSubscriptions`, `FavaObservations`, optional
/// `FavaRouting` (`Some` from [`Fava::subscribe`], `None` from [`RouterContext::subscribe`]), and
/// the read-only logged-in session it resolves when starting.
#[derive(Clone)]
struct SubscribeOps {
    subscriptions: FavaSubscriptions,
    observations: FavaObservations,
    routing: Option<FavaRouting>,
    session: Live<Option<Session>>,
}

/// What [`PublishBuilder`] needs to start: `FavaPublications` and the read-only logged-in session
/// it resolves when starting.
#[derive(Clone)]
struct PublishOps {
    publications: FavaPublications,
    session: Live<Option<Session>>,
}

/// The settings chained on a `subscribe` or `publish`, resolved into a [`Scope`] when it starts.
#[derive(Clone, Default)]
struct Settings {
    session: Option<Session>,
    use_relays: Option<bool>,
    on_relays: BTreeSet<RelayUrl>,
    only_on_relays: Option<BTreeSet<RelayUrl>>,
}

impl Settings {
    /// The scope an operation starting now runs under. A session chained on the builder wins over
    /// the logged-in one; `only_on_relays` wins over `on_relays`, whatever the order of the calls.
    fn resolve(&self, session: &Live<Option<Session>>) -> Scope {
        self.scope_as(self.session_now(session))
    }

    /// The session an operation starting now runs as: the chained one, or the one logged in now.
    fn session_now(&self, session: &Live<Option<Session>>) -> Option<Session> {
        self.session
            .clone()
            .or_else(|| (*session.snapshot()).clone())
    }

    /// [`resolve`](Self::resolve) with the session already read, so one operation reads it once.
    fn scope_as(&self, session: Option<Session>) -> Scope {
        let mut scope = Scope::default();
        if let Some(session) = session {
            scope = scope.with_session(session);
        }
        if let Some(use_relays) = self.use_relays {
            scope = scope.with_use_relays(use_relays);
        }
        match &self.only_on_relays {
            Some(relays) => scope.with_exclusive_relays(relays.iter().cloned()),
            None => scope.with_on_relays(self.on_relays.iter().cloned()),
        }
    }
}

/// Lower-layer context passed to [`PreparedRouter::new`] during [`FavaBuilder::build`], before
/// `FavaRouting` and [`Fava`] are constructed.
///
/// Exposes only owners strictly below `FavaRouting` (`FavaEvents`, `FavaObservations`,
/// `FavaRelayPools`, `FavaSubscriptions` via unrouted [`subscribe`](Self::subscribe), and
/// read-only `session()`), so routers reuse the SDK's cache, live subscriptions, and relay pool
/// without invoking routing or forming an ownership cycle back into [`Fava`].
#[derive(Clone)]
pub struct RouterContext {
    events: FavaEvents,
    observations: FavaObservations,
    pool: FavaRelayPools,
    subscriptions: FavaSubscriptions,
    session: Live<Option<Session>>,
}

impl RouterContext {
    /// Event input and cache query handle.
    pub fn events(&self) -> FavaEvents {
        self.events.clone()
    }

    /// Live and one-shot cache observation handle.
    pub fn observations(&self) -> FavaObservations {
        self.observations.clone()
    }

    /// The shared relay pool, with lookup by URL.
    pub fn pool(&self) -> FavaRelayPools {
        self.pool.clone()
    }

    /// The currently logged-in session, read-only.
    pub fn session(&self) -> Live<Option<Session>> {
        self.session.clone()
    }

    /// Begins a live observation of `filters` reusing [`SubscribeBuilder`] and the shared
    /// `FavaSubscriptions` recent-check memory without ever invoking or retaining `FavaRouting`.
    pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder {
        SubscribeBuilder {
            ops: SubscribeOps {
                subscriptions: self.subscriptions.clone(),
                observations: self.observations.clone(),
                routing: None,
                session: self.session.clone(),
            },
            settings: Settings::default(),
            filters: filters.into(),
            on_change: None,
            on_event_seen: None,
            on_eose: None,
            on_closed: None,
            on_skipped: None,
            accepted_staleness: None,
            groupable: true,
            close_on_eose: false,
            skip_cache: false,
            capture: None,
            local_only: false,
        }
    }
}

/// A router whose construction runs during [`FavaBuilder::build`] with a [`RouterContext`]. A
/// router crate's `build` or `builder(...).build()` returns one, so routers of different types
/// make one list for [`FavaBuilder::routers`].
///
/// ```text
/// let fava = Fava::builder(store, cache, pool)
///     .routers([AppRouter::build([a]), OutboxRouter::builder([idx]).build()])
///     .build()?;
/// ```
///
/// An app's own router is `PreparedRouter::new(|_| MyRouter::default())`; a router that reads
/// cached events or opens unrouted relay subscriptions, as `fava-router-outbox` does, uses the
/// `&RouterContext` it is given.
///
/// A prepared router is a recipe: each `Fava` it is listed for builds its own router from it, so
/// one value can be listed for several (a Swift app holds it as an object and cannot give it up).
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PreparedRouter(Build);

/// What a prepared router does for each `Fava`: add its router to the list, given the
/// [`RouterContext`] of lower-layer owners.
type Build = Arc<dyn Fn(&RouterContext, Routers) -> Routers + Send + Sync>;

impl PreparedRouter {
    /// Builds the router when [`FavaBuilder::build`] assembles, with the [`RouterContext`] of
    /// lower-layer owners, once for each `Fava` this value is listed for.
    pub fn new<R: Router>(build: impl Fn(&RouterContext) -> R + Send + Sync + 'static) -> Self {
        Self(Arc::new(move |ctx, routers| routers.with(build(ctx))))
    }
}

/// Configuration for a [`Fava`] instance, completed by [`build`](Self::build).
///
/// All optional setup (routers, encryption store, recent-check capacity) is applied before any
/// router is constructed and before restored publication delivery starts, so every `Fava` clone
/// and router sees the exact same configuration.
#[derive(Clone)]
#[must_use = "a Fava instance is not assembled until `.build()`"]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct FavaBuilder {
    publication_store: Arc<dyn PublicationStore>,
    event_cache: Arc<dyn EventCache>,
    pool: FavaRelayPoolsBuilder,
    routers: Vec<PreparedRouter>,
    auth_policies: Vec<PreparedAuthPolicy>,
    encryption_store: Option<Arc<dyn EncryptionStore>>,
    recent_check_capacity: Option<NonZeroUsize>,
}

impl FavaBuilder {
    /// Sets the routers to build and install in the order given. An empty list (the default)
    /// routes nothing, so only explicit relays and the cache serve. Replaces an earlier call.
    pub fn routers(mut self, routers: impl IntoIterator<Item = PreparedRouter>) -> Self {
        self.routers = routers.into_iter().collect();
        self
    }

    /// Sets the ordered NIP-42 authentication policies to build and install before routers and
    /// restored publication delivery start. An empty list (the default) declines every challenge.
    /// Replaces an earlier call.
    pub fn auth_policies(mut self, policies: impl IntoIterator<Item = PreparedAuthPolicy>) -> Self {
        self.auth_policies = policies.into_iter().collect();
        self
    }

    /// Keeps decrypted payloads in `store`: [`Fava::decrypt`] reads it before asking the signer
    /// and records what the signer decrypted, and [`Fava::encrypt`] records what it encrypted.
    /// Without one, every decryption asks the signer.
    pub fn encryption_store(mut self, store: impl EncryptionStore) -> Self {
        self.encryption_store = Some(Arc::new(store));
        self
    }

    /// Sets how many recent relay checks subscriptions remember (default 100,000 keys).
    pub fn recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self {
        self.recent_check_capacity = Some(capacity);
        self
    }

    /// Assembles the owners behind reads, signing and publication.
    ///
    /// Nobody is logged in: unsigned publications restored from `publication_store` wait with
    /// `SignerUnavailable` until [`Fava::log_in`] provides their author's signer.
    ///
    /// Everything is set up before it returns: `pool` is completed with the event input,
    /// `subscriptions` is configured with `recent_check_capacity`, `encryption_store` is stored
    /// immutably, `routers` are built and installed in the order given, and delivery of restored
    /// and new publications starts last.
    pub fn build(self) -> Result<Fava, StoreFailure> {
        let publications = FavaPublications::open(self.publication_store)?;
        let events = FavaEvents::new(self.event_cache);
        let observations = FavaObservations::new(events.clone());
        let session = Value::new(None);
        let current_pubkey = Value::new(None);
        let input = events.input();
        let settled = Arc::clone(&input.settled);
        publications.on_event(events.local_event_callback());
        publications.on_stop(events.stop_callback());
        publications.on_intended_relays(events.intention_callback());
        publications.restore_events();
        let (restored, ready) = std::sync::mpsc::sync_channel(0);
        (input.settled)(Box::new(move || {
            restored
                .send(())
                .expect("startup waits for restored events")
        }));
        ready.recv().expect("restored events reach the cache");

        let auth_ctx = AuthContext::new(events.clone(), observations.clone(), session.live());
        let policies: Arc<[Arc<dyn AuthenticationPolicy>]> = self
            .auth_policies
            .into_iter()
            .map(|policy| (policy.0)(&auth_ctx))
            .collect::<Vec<_>>()
            .into();
        let relays = self.pool.auth_policies(policies).build(input);

        let relay_for = {
            let relays = relays.clone();
            Arc::new(move |url: &RelayUrl, account: Option<PublicKey>| {
                relays.relay(url.clone(), account)
            })
        };
        let mut subscriptions = FavaSubscriptions::builder(relay_for, settled);
        if let Some(capacity) = self.recent_check_capacity {
            subscriptions = subscriptions.recent_check_capacity(capacity);
        }
        let subscriptions = subscriptions.build();

        let router_ctx = RouterContext {
            events,
            observations: observations.clone(),
            pool: relays.clone(),
            subscriptions: subscriptions.clone(),
            session: session.live(),
        };
        let routers = self
            .routers
            .into_iter()
            .fold(Routers::new(), |routers, router| {
                (router.0)(&router_ctx, routers)
            });
        let routing = FavaRouting::new();
        routing.install(routers);

        let pub_relays = relays.clone();
        publications.start_delivery(routing.clone(), move |url, account| {
            pub_relays.relay(url, account)
        });

        let inner = Arc::new(Inner {
            observations,
            routing,
            relays,
            subscriptions,
            publications,
            encryption_store: self.encryption_store,
            session,
            current_pubkey,
            session_lock: Mutex::new(()),
        });
        Ok(Fava { inner })
    }
}

/// Assembles existing owners and only forwards full relay records to fava-events.
///
/// All app operations enter here: [`query`](Self::query), [`subscribe`](Self::subscribe),
/// [`sign`](Self::sign), [`publish`](Self::publish) and [`publication`](Self::publication). Each
/// of `query`, `subscribe` and `publish` returns a builder whose relay settings are chained on it.
/// There are no app-wide relay settings: an app's own relays are an `AppRouter` router passed to
/// [`FavaBuilder::routers`].
///
/// See the [crate-level example](crate) for the operations used together in one flow.
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct Fava {
    inner: Arc<Inner>,
}

impl Fava {
    /// Begins configuring a `Fava` instance over `publication_store`, `event_cache` and `pool`.
    /// Chain optional setup (`.routers(...)`, `.encryption_store(...)`,
    /// `.recent_check_capacity(...)`) and finish with [`.build()`](FavaBuilder::build).
    ///
    /// ```text
    /// let fava = Fava::builder(
    ///     store,
    ///     cache,
    ///     FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60)),
    /// )
    /// .routers([AppRouter::build([app_relay]), OutboxRouter::builder([indexer]).build()])
    /// .build()?;
    /// ```
    pub fn builder(
        publication_store: impl PublicationStore,
        event_cache: Arc<dyn EventCache>,
        pool: FavaRelayPoolsBuilder,
    ) -> FavaBuilder {
        FavaBuilder {
            publication_store: Arc::new(publication_store),
            event_cache,
            pool,
            routers: Vec::new(),
            auth_policies: Vec::new(),
            encryption_store: None,
            recent_check_capacity: None,
        }
    }

    /// The router of type `R` (the first one, in routing order) as a clone of its handle, so the
    /// app keeps none of its own: `fava.router::<AppRouter>()`, then `.add(url)`. `None` when no
    /// router of type `R` is installed.
    pub fn router<R: Router + Clone>(&self) -> Option<R> {
        self.inner.routing.router::<R>()
    }
    /// The shared relay pool, with lookup by URL.
    pub fn pool(&self) -> FavaRelayPools {
        self.inner.relays.clone()
    }
    /// Checks every pooled relay connection (`self.pool().check_connections()`): probes
    /// `Connected` sockets immediately, cancels backoff on `Retrying` relays, and does nothing
    /// on `Disconnected` relays.
    pub fn check_connections(&self) {
        self.inner.relays.check_connections();
    }
    /// Acts as `session` from now on: a signer, or a read-only key. Later operations, and
    /// unsigned publications restored from the store, use it. A logged-in signer is bound to the
    /// restored unsigned, unfinished publications by its key that have no signer yet, and
    /// delivery of each resumes; repeating the call is harmless. Operations already started keep
    /// the session they started with.
    pub fn log_in(&self, session: impl Into<Session>) {
        let session = session.into();
        {
            let _applying = self
                .inner
                .session_lock
                .lock()
                .expect("Fava session lock poisoned");
            self.set_session(Some(session.clone()));
        }
        if let Session::Signer(signer) = session {
            self.inner.publications.bind_signer(signer);
        }
    }
    /// Logs out. Nothing is taken back: a publication already bound to a signer keeps it and
    /// finishes.
    pub fn log_out(&self) {
        let _applying = self
            .inner
            .session_lock
            .lock()
            .expect("Fava session lock poisoned");
        self.set_session(None);
    }
    /// Snapshots the active account for an operation that needs a stable acting session.
    pub fn active_session(&self) -> Option<Session> {
        (*self.inner.session.snapshot()).clone()
    }

    /// The logged-in key, live. It wakes only when a log-in or log-out changes the key.
    pub fn current_pubkey(&self) -> Live<Option<PublicKey>> {
        self.inner.current_pubkey.live()
    }
    /// Whether the logged-in session can sign, live: `false` when logged out or read-only.
    pub fn can_sign(&self) -> Live<bool> {
        self.inner.session.live().map(|session| {
            session
                .as_ref()
                .is_some_and(|session| session.signer().is_some())
        })
    }

    /// Callers hold `session_lock`.
    fn set_session(&self, session: Option<Session>) {
        let key = session.as_ref().map(Session::public_key);
        self.inner
            .session
            .set(session)
            .expect("Fava session stays open while Fava exists");
        if *self.inner.current_pubkey.snapshot() != key {
            self.inner
                .current_pubkey
                .set(key)
                .expect("Fava session stays open while Fava exists");
        }
    }

    fn subscribe_ops(&self) -> SubscribeOps {
        SubscribeOps {
            subscriptions: self.inner.subscriptions.clone(),
            observations: self.inner.observations.clone(),
            routing: Some(self.inner.routing.clone()),
            session: self.inner.session.live(),
        }
    }

    fn publish_ops(&self) -> PublishOps {
        PublishOps {
            publications: self.inner.publications.clone(),
            session: self.inner.session.live(),
        }
    }

    /// How many subscriptions the app has open: each [`subscribe`](Self::subscribe) started and
    /// not yet [`stop`](Subscription::stop)ped or dropped, the ones a live query or a filter field
    /// starts included. [`close`](Subscription::close) keeps one open, since it still watches the
    /// cache. A plain read taken when called; REQs on the relays are counted through
    /// [`relays`](Self::relays) instead.
    pub fn subscriptions_open(&self) -> usize {
        self.inner.observations.open()
    }
    /// Begins a one-shot read of the known events matching any of `filters`. A live filter is
    /// read once. It requests no relay work and ends in [`QueryBuilder::get`].
    pub fn query(&self, filters: impl Into<Vec<Filter>>) -> QueryBuilder {
        QueryBuilder {
            observations: self.inner.observations.clone(),
            filters: filters.into(),
            only_on_relays: None,
        }
    }
    /// Begins a live observation of `filters`. Its relay demand goes to the relays routers
    /// choose, plus any chained [`on_relays`](SubscribeBuilder::on_relays), or only to
    /// [`only_on_relays`](SubscribeBuilder::only_on_relays). Nothing takes effect until
    /// [`SubscribeBuilder::start`].
    pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder {
        SubscribeBuilder {
            ops: self.subscribe_ops(),
            settings: Settings::default(),
            filters: filters.into(),
            on_change: None,
            on_event_seen: None,
            on_eose: None,
            on_closed: None,
            on_skipped: None,
            accepted_staleness: None,
            groupable: true,
            close_on_eose: false,
            skip_cache: false,
            capture: None,
            local_only: false,
        }
    }
    /// Asks the logged-in session's signer to finalize and sign `draft` ([`Signer::sign`]) and
    /// returns the signed event. The session is the one logged in when this is called. An `Event`
    /// or `&Event` becomes a fresh draft: its author, creation time, id and signature are
    /// replaced. Nobody logged in, or a read-only session, fails with `SignError::NoSigner`. An
    /// offline remote signer keeps the future pending; dropping it abandons the request. To sign as
    /// another signer, call that signer's [`Signer::sign`].
    pub fn sign(
        &self,
        draft: impl Into<EventBuilder>,
    ) -> impl std::future::Future<Output = Result<Event, SignError>> + Send + 'static {
        let signer = (*self.inner.session.snapshot())
            .as_ref()
            .and_then(Session::signer)
            .cloned();
        let draft = draft.into();
        async move { signer.ok_or(SignError::NoSigner)?.sign(draft).await }
    }
    /// The plaintext of `event`'s encrypted content for the logged-in session, beside the event,
    /// which is left as it is. The other party is [`fava_signer::peer`]'s; the encryption store
    /// answers first, so a payload it holds needs no signer (a read-only session reads it too);
    /// otherwise the logged-in signer decrypts NIP-04 or NIP-44 ([`Signer::decrypt`]) and the
    /// store records the result. Empty content is empty plaintext and asks nothing. Nobody logged
    /// in fails with `EncryptionError::NoSigner`, as does a read-only session on a store miss.
    pub fn decrypt(
        &self,
        event: &Event,
    ) -> impl std::future::Future<Output = Result<Decrypted, EncryptionError>> + Send + 'static
    {
        let event = event.clone();
        let session = (*self.inner.session.snapshot()).clone();
        let store = self.inner.encryption_store.clone();
        async move {
            if event.content.is_empty() {
                return Ok(Decrypted {
                    event,
                    plaintext: String::new(),
                });
            }
            let session = session.ok_or(EncryptionError::NoSigner)?;
            let me = session.public_key();
            let peer = fava_signer::peer(&event, me);
            let kept = store
                .as_ref()
                .and_then(|store| store.plaintext(me, peer, &event.content));
            if let Some(plaintext) = kept {
                return Ok(Decrypted { event, plaintext });
            }
            let signer = session.signer().ok_or(EncryptionError::NoSigner)?;
            let plaintext = signer.decrypt(peer, &event.content).await?;
            if let Some(store) = &store {
                store.record(me, peer, &event.content, &plaintext);
            }
            Ok(Decrypted { event, plaintext })
        }
    }
    /// The NIP-44 ciphertext of `plaintext` from the logged-in signer to `peer`, recorded in the
    /// encryption store. To encrypt a draft's content, set it as an [`Encrypted`] value and call
    /// `draft.encrypt(&fava)`. Nobody logged in, or a read-only session, fails with
    /// `EncryptionError::NoSigner`; a signer without NIP-44 with `EncryptionError::NoEncryption`.
    pub fn encrypt(
        &self,
        peer: PublicKey,
        plaintext: &str,
    ) -> impl std::future::Future<Output = Result<String, EncryptionError>> + Send + 'static {
        let encrypted = self.encrypt_from_session(Some(peer), plaintext);
        async move { Ok(encrypted.await?.1) }
    }

    /// The logged-in signer's NIP-44 encryption to `peer` (`None`: its own key), recorded in the
    /// store, with the key it encrypted from.
    fn encrypt_from_session(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> impl std::future::Future<Output = Result<(PublicKey, String), EncryptionError>> + Send + 'static
    {
        let signer = (*self.inner.session.snapshot())
            .as_ref()
            .and_then(Session::signer)
            .cloned();
        let store = self.inner.encryption_store.clone();
        let plaintext = plaintext.to_owned();
        async move {
            let signer = signer.ok_or(EncryptionError::NoSigner)?;
            let (me, ciphertext) = Encryptor::encrypt(&signer, peer, &plaintext).await?;
            if let Some(store) = &store {
                store.record(me, peer.unwrap_or(me), &ciphertext, &plaintext);
            }
            Ok((me, ciphertext))
        }
    }
    /// Begins publishing `event`: an event builder (an `EventBuilder` or a protocol crate's draft
    /// that converts into one), which [`PublishBuilder::start`] finalizes with the publishing
    /// session's key, or an `Event` or `Arc<Event>`, published as it is ([`Publishable`]).
    /// Nothing is sent until [`PublishBuilder::start`].
    pub fn publish(&self, event: impl Into<Publishable>) -> PublishBuilder {
        PublishBuilder {
            ops: self.publish_ops(),
            settings: Settings::default(),
            event: event.into(),
        }
    }
    /// The current state of a publication, by its id.
    pub fn publication(&self, id: PublicationId) -> Option<Live<PublicationState>> {
        self.inner.publications.publication(id)
    }
    /// Every currently retained publication (restored and in-session), ordered by id.
    pub fn publications(&self) -> Vec<Live<PublicationState>> {
        self.inner.publications.publications()
    }
    /// Stops this publication's remaining delivery work, retaining its readable progress.
    pub fn stop_publication(&self, id: PublicationId) {
        self.inner.publications.stop(id);
    }
}

/// Drafts encrypt with the logged-in signer: `draft.encrypt(&fava)`, through
/// [`Fava::encrypt`]'s recording.
impl Encryptor for Fava {
    type Error = EncryptionError;

    fn encrypt(
        &self,
        peer: Option<PublicKey>,
        plaintext: &str,
    ) -> impl std::future::Future<Output = Result<(PublicKey, String), EncryptionError>> + Send
    {
        self.encrypt_from_session(peer, plaintext)
    }
}

/// A one-shot read being described. It ends in [`get`](Self::get).
#[derive(Clone)]
#[must_use = "a query does nothing until `.get()`"]
pub struct QueryBuilder {
    observations: FavaObservations,
    filters: Vec<Filter>,
    only_on_relays: Option<BTreeSet<RelayUrl>>,
}

impl QueryBuilder {
    /// Admits events one of `relays` accepted or returned on a REQ, or that an active publication
    /// currently intends to send there. A query does no relay work, so this is its one relay setting.
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.only_on_relays = Some(relays.into_iter().collect());
        self
    }

    /// The known events matching any of the filters now, newest first. A live filter is read once.
    ///
    /// A [`LiveQuery`] field is read the same way: started once with this query's relay setting
    /// and no relay work, whatever the nested query chains, read, and stopped. It needs a Tokio
    /// runtime, because a nested query's observation spawns its refilter task.
    pub fn get(self) -> Result<Vec<Arc<Event>>, CacheError> {
        let nested = NestedQueries::new(Config {
            settings: Settings {
                use_relays: Some(false),
                only_on_relays: self.only_on_relays.clone(),
                ..Settings::default()
            },
            skip_cache: false,
            local_only: true,
        });
        let filters = filter::fold(&self.filters, &nested);
        let found = self
            .observations
            .query(&filters.used.snapshot(), self.only_on_relays.as_ref());
        nested.stop();
        found
    }
}

/// A publication being described. Nothing is published until [`start`](Self::start).
///
/// ```no_run
/// # use std::sync::Arc;
/// # use fava::Fava;
/// # use fava_event_builder::EventBuilder;
/// # use fava_primitives::{Event, RelayUrl};
/// # fn demo(fava: Fava, seen: Arc<Event>, relay1: RelayUrl) {
/// let note = fava.publish(EventBuilder::new().kind(1).set_content("hello")).start();
/// let copy = fava.publish(seen).only_on_relays([relay1]).start();
/// # }
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
#[must_use = "a publication does nothing until `.start()`"]
pub struct PublishBuilder {
    ops: PublishOps,
    settings: Settings,
    event: Publishable,
}

impl PublishBuilder {
    /// Relays to publish to in addition to the destinations routers discover. Replaces an earlier
    /// call. Ignored when [`only_on_relays`](Self::only_on_relays) is set, whatever the order.
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.settings.on_relays = relays.into_iter().collect();
        self
    }

    /// The only relays to publish to: routers are not consulted, even when the set is empty (an
    /// empty set has nowhere to deliver and fails with `PublishError::NoDeliveryPath`).
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.settings.only_on_relays = Some(relays.into_iter().collect());
        self
    }

    /// Whether the publication does relay work: `false` leaves it nowhere to deliver and fails
    /// with `PublishError::NoDeliveryPath`.
    pub fn use_relays(mut self, use_relays: bool) -> Self {
        self.settings.use_relays = Some(use_relays);
        self
    }

    /// Publishes as `session` instead of the logged-in one: a signer, or a public key (read-only).
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.settings.session = Some(session.into());
        self
    }

    /// Starts publishing to the chained relays, plus routers' incremental picks unless
    /// `only_on_relays` was set. A builder is finalized now, authored by the session's key unless
    /// it names an author (no session: `PublishError::NoSigner`; no kind: `PublishError::Build`).
    /// An unsigned event is signed by the session's signer, which must be its author's: otherwise
    /// `PublishError::NoSigner` or `PublishError::SignerMismatch`. A signed event is published as
    /// the session whoever authored it. The session is the chained one, or the one logged in now.
    pub fn start(self) -> Result<PublicationId, PublishError> {
        let scope = self.settings.resolve(&self.ops.session);
        self.ops.publications.publish(self.event, scope)
    }
}

type SeenHook = Arc<dyn Fn(&Arc<Event>, &RelayUrl) + Send + Sync>;
type RelayHook = Arc<dyn Fn(&Subscription, &RelayUrl) + Send + Sync>;
type ClosedHook = Arc<dyn Fn(&Subscription, &RelayUrl, &str) + Send + Sync>;

/// A subscription being described. Nothing takes effect until [`start`](Self::start): no
/// observation opens, no relay is asked, no callback can run.
///
/// Every callback runs on the event worker, in one order: each after the event it concerns was
/// handled, and `on_eose` after that relay's answer reached `on_change`. A callback may call
/// [`Fava::subscribe`] and [`Subscription::close`]; it runs inside the Tokio runtime that was
/// current at `start`, if any. A callback that never returns stalls every callback and every
/// event behind it.
///
/// A callback set again does not replace the earlier one: both run, in the order they were set.
/// The builder is `Clone`, so one description can be started several times or handed to a reader
/// (such as `fava-feed`) that starts subscriptions of its own beside the callbacks it finds.
///
/// ```no_run
/// # use fava::{Fava, Filter};
/// # use fava_primitives::RelayUrl;
/// # fn demo(fava: Fava, filter: Filter, relay1: RelayUrl, relay2: RelayUrl) {
/// let subscription = fava
///     .subscribe(filter)
///     .skip_cache()
///     .on_relays([relay1, relay2])
///     .on_change(|change| println!("{} new", change.added_or_updated.len()))
///     .on_event_seen(|event, relay| println!("{} seen on {relay}", event.id))
///     .on_eose(|sub, relay| println!("{relay} is caught up"))
///     .on_closed(|sub, relay, message| println!("{relay} closed it: {message}"))
///     .on_skipped(|sub, relay| println!("{relay} was not asked"))
///     .accepted_staleness(std::time::Duration::from_secs(3600))
///     .start();
/// # }
/// ```
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
#[must_use = "a subscription does nothing until `.start()`"]
pub struct SubscribeBuilder {
    ops: SubscribeOps,
    settings: Settings,
    filters: Vec<Filter>,
    on_change: Option<ObservationChangeCallback>,
    on_event_seen: Option<SeenHook>,
    on_eose: Option<RelayHook>,
    on_closed: Option<ClosedHook>,
    on_skipped: Option<RelayHook>,
    accepted_staleness: Option<std::time::Duration>,
    groupable: bool,
    close_on_eose: bool,
    skip_cache: bool,
    capture: Option<Arc<live_query::Bindings>>,
    local_only: bool,
}

impl SubscribeBuilder {
    /// Relays to ask in addition to the destinations routers discover. Replaces an earlier call.
    /// Ignored when [`only_on_relays`](Self::only_on_relays) is set, whatever the order.
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.settings.on_relays = relays.into_iter().collect();
        self
    }

    /// The only relays to ask. Admits events one accepted or returned on a REQ, and events an
    /// active publication currently intends to send to one. Routers are not consulted, even
    /// when the set is empty: an empty set does no relay work.
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self {
        self.settings.only_on_relays = Some(relays.into_iter().collect());
        self
    }

    /// Whether the subscription does relay work: `false` opens no REQ. It still shows events
    /// already known locally, and those that arrive by other means.
    pub fn use_relays(mut self, use_relays: bool) -> Self {
        self.settings.use_relays = Some(use_relays);
        self
    }

    /// Runs the subscription as `session` instead of the logged-in one.
    pub fn with_session(mut self, session: impl Into<Session>) -> Self {
        self.settings.session = Some(Session::ReadOnly(session.into().public_key()));
        self
    }

    /// The filters the subscription reads, as given.
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    /// The same description reading `filters`, callbacks and settings kept.
    pub fn with_filters(mut self, filters: impl Into<Vec<Filter>>) -> Self {
        self.filters = filters.into();
        self
    }

    /// Receives the events the observation selects: the initial ones before [`start`](Self::start)
    /// returns, later added or updated events and removed ids afterwards, serialized.
    pub fn on_change(self, callback: impl Fn(ObservationChange) + Send + Sync + 'static) -> Self {
        self.on_change_admitted(move |change| {
            callback(change);
            ObservationAdmission::Accepted
        })
    }

    /// Like [`on_change`](Self::on_change), but lets the consumer report non-blocking admission
    /// (`Accepted`, `Backpressured`, or `Closed`) so slow consumers never stall relay ingest.
    pub fn on_change_admitted(
        mut self,
        callback: impl Fn(ObservationChange) -> ObservationAdmission + Send + Sync + 'static,
    ) -> Self {
        self.on_change = Some(match self.on_change.take() {
            Some(earlier) => {
                Arc::new(
                    move |change: ObservationChange| match earlier(change.clone()) {
                        ObservationAdmission::Accepted => callback(change),
                        other => other,
                    },
                )
            }
            None => Arc::new(callback),
        });
        self
    }

    /// Hears every `EVENT` frame on this subscription's requests whose event `fava-events`
    /// verified and kept or already held, with the verified event and the relay it came from:
    /// repeats included (the held copy). Never runs for an invalid, deleted or expired event.
    /// Runs after the event was handled and `on_change` ran.
    pub fn on_event_seen(
        mut self,
        callback: impl Fn(&Arc<Event>, &RelayUrl) + Send + Sync + 'static,
    ) -> Self {
        self.on_event_seen = Some(match self.on_event_seen.take() {
            Some(earlier) => Arc::new(move |event: &Arc<Event>, relay: &RelayUrl| {
                earlier(event, relay);
                callback(event, relay);
            }),
            None => Arc::new(callback),
        });
        self
    }

    /// Hears a relay's `EOSE` on one of this subscription's requests. A request that joins one
    /// that already had its `EOSE` hears it at once and only the frames after it. Can repeat after
    /// a reconnect.
    pub fn on_eose(
        mut self,
        callback: impl Fn(&Subscription, &RelayUrl) + Send + Sync + 'static,
    ) -> Self {
        self.on_eose = Some(match self.on_eose.take() {
            Some(earlier) => Arc::new(move |subscription: &Subscription, relay: &RelayUrl| {
                earlier(subscription, relay);
                callback(subscription, relay);
            }),
            None => Arc::new(callback),
        });
        self
    }

    /// Hears a relay closing one of this subscription's requests, with its message. `CLOSED` is not
    /// terminal: a reconnect rewrites the request and this can run again.
    pub fn on_closed(
        mut self,
        callback: impl Fn(&Subscription, &RelayUrl, &str) + Send + Sync + 'static,
    ) -> Self {
        self.on_closed = Some(match self.on_closed.take() {
            Some(earlier) => Arc::new(
                move |subscription: &Subscription, relay: &RelayUrl, message: &str| {
                    earlier(subscription, relay, message);
                    callback(subscription, relay, message);
                },
            ),
            None => Arc::new(callback),
        });
        self
    }

    /// Hears a relay that was wanted but not asked, because a recent check covers everything
    /// wanted from it (see [`accepted_staleness`](Self::accepted_staleness)). Can repeat, and a
    /// later refresh can overturn it by asking the relay.
    pub fn on_skipped(
        mut self,
        callback: impl Fn(&Subscription, &RelayUrl) + Send + Sync + 'static,
    ) -> Self {
        self.on_skipped = Some(match self.on_skipped.take() {
            Some(earlier) => Arc::new(move |subscription: &Subscription, relay: &RelayUrl| {
                earlier(subscription, relay);
                callback(subscription, relay);
            }),
            None => Arc::new(callback),
        });
        self
    }

    /// A relay whose recent check is at most `staleness` old is not asked for the authors of
    /// replaceable events that check covers. See
    /// `fava_subscriptions::FavaSubscriptions::subscribe`.
    pub fn accepted_staleness(mut self, staleness: std::time::Duration) -> Self {
        self.accepted_staleness = Some(staleness);
        self
    }

    /// Removes [`accepted_staleness`](Self::accepted_staleness): every relay is asked.
    pub fn without_accepted_staleness(mut self) -> Self {
        self.accepted_staleness = None;
        self
    }

    /// Whether this subscription's requests may share a relay `REQ` with equal ones (default
    /// `true`). With `false` it has a `REQ` of its own: it joins nothing and nothing joins it, so
    /// it never starts as a late joiner.
    pub fn groupable(mut self, groupable: bool) -> Self {
        self.groupable = groupable;
        self
    }

    /// Ends each relay's request at that relay's `EOSE` instead of keeping it open, so a relay
    /// that answers at once is released without waiting for a slower one. The observation stays
    /// open until [`Subscription::stop`]: events other subscriptions or publishes bring still
    /// reach `on_change`. A relay that answered is not asked again for the same filters; changed
    /// filters, or a relay newly routed, are asked. A `REQ` shared with another subscription stays
    /// open for it. A nested query opts in on its own builder before
    /// [`flat_map`](Self::flat_map); the outer setting does not reach it.
    pub fn close_on_eose(mut self) -> Self {
        self.close_on_eose = true;
        self
    }

    /// Reads nothing stored, at start or when the filters change: the subscription starts empty
    /// and receives every matching event that arrives afterwards, from its relays, from other
    /// subscriptions or from a local publish, repeats of events the cache holds included. It asks
    /// its relays itself, so it also sets [`groupable(false)`](Self::groupable) and removes
    /// [`accepted_staleness`](Self::accepted_staleness). Its events are still written to the cache.
    pub fn skip_cache(mut self) -> Self {
        self.skip_cache = true;
        self
    }

    /// Opens the observation and the relay demand, with everything described so far in effect from
    /// the first request on. The session is the chained one, or the one logged in now, and the
    /// subscription keeps it. The returned handle is the one the callbacks receive.
    pub fn start(self) -> Subscription {
        self.start_inner(false)
    }

    /// Starts the cache observation with relay demand already closed, including every newly
    /// owned nested query. Captured upstream query dependencies retain their own lifetime.
    pub fn start_closed(self) -> Subscription {
        self.start_inner(true)
    }

    fn start_inner(self, closed: bool) -> Subscription {
        // Read once: the outer and its nested queries run as the same account (read-only; read
        // subscriptions and nested queries never retain a signer).
        let session = self
            .settings
            .session_now(&self.ops.session)
            .map(|session| Session::ReadOnly(session.public_key()));
        let local_only = self.local_only || closed;
        let scope = if local_only {
            self.settings
                .scope_as(session.clone())
                .with_use_relays(false)
        } else {
            self.settings.scope_as(session.clone())
        };
        // What the queries in the filters' fields inherit: these settings and that session.
        let nested = NestedQueries::with_bindings(
            Config {
                settings: Settings {
                    session,
                    ..self.settings.clone()
                },
                skip_cache: self.skip_cache,
                local_only,
            },
            self.capture.clone().unwrap_or_default(),
        );
        let Self {
            ops,
            filters,
            on_change,
            on_event_seen,
            on_eose,
            on_closed,
            on_skipped,
            accepted_staleness,
            groupable,
            close_on_eose,
            skip_cache,
            ..
        } = self;
        // A skip-cache subscription always asks its relays itself, whatever order the setters ran.
        let (groupable, accepted_staleness) = if skip_cache {
            (false, None)
        } else {
            (groupable, accepted_staleness)
        };
        // The callbacks run on the event worker, a plain thread: they enter the runtime that was
        // current here.
        let runtime = tokio::runtime::Handle::try_current().ok();
        let on_change: ObservationChangeCallback = match on_change {
            Some(callback) => {
                let runtime = runtime.clone();
                Arc::new(move |change| entered(&runtime, || callback(change)))
            }
            None => Arc::new(|_| ObservationAdmission::Accepted),
        };
        let folded = filter::fold(&filters, &nested);
        let observation = Arc::new(ops.observations.observe(
            folded.used.clone(),
            scope.exclusive_relays().cloned(),
            !skip_cache,
            on_change,
        ));
        // Current: the observation has delivered the changes for the filters its inputs give now,
        // and every query under them is current.
        let current = {
            let (used, whole, delivered) = (folded.used, folded.whole, observation.delivered());
            Live::derived(
                [
                    Input::from(&used),
                    Input::from(&whole),
                    Input::from(&delivered),
                ],
                move || {
                    *whole.snapshot()
                        && delivered.snapshot().as_deref() == Some(used.snapshot().as_slice())
                },
            )
        };
        // A hook gets the handle by joining the observation to the demand it is called with.
        let handle = |observation: &Arc<Observation>,
                      nested: &Arc<NestedQueries>,
                      current: &Live<bool>,
                      demand: &fava_subscriptions::RelayRequests| {
            Subscription::of(
                Arc::clone(observation),
                demand.clone(),
                Arc::clone(nested),
                current.clone(),
            )
        };
        let hooks = Hooks {
            on_event_seen: on_event_seen.map(|callback| {
                let runtime = runtime.clone();
                Arc::new(
                    move |_: &fava_subscriptions::RelayRequests,
                          event: &Arc<Event>,
                          relay: &RelayUrl| {
                        entered(&runtime, || callback(event, relay));
                    },
                ) as _
            }),
            on_eose: on_eose.map(|callback| {
                let (runtime, observation, nested, current) = (
                    runtime.clone(),
                    Arc::clone(&observation),
                    Arc::clone(&nested),
                    current.clone(),
                );
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests, relay: &RelayUrl| {
                        entered(&runtime, || {
                            callback(&handle(&observation, &nested, &current, demand), relay)
                        });
                    },
                ) as _
            }),
            on_closed: on_closed.map(|callback| {
                let (runtime, observation, nested, current) = (
                    runtime.clone(),
                    Arc::clone(&observation),
                    Arc::clone(&nested),
                    current.clone(),
                );
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests,
                          relay: &RelayUrl,
                          message: &str| {
                        entered(&runtime, || {
                            callback(
                                &handle(&observation, &nested, &current, demand),
                                relay,
                                message,
                            );
                        });
                    },
                ) as _
            }),
            on_skipped: on_skipped.map(|callback| {
                let (runtime, observation, nested, current) = (
                    runtime.clone(),
                    Arc::clone(&observation),
                    Arc::clone(&nested),
                    current.clone(),
                );
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests, relay: &RelayUrl| {
                        entered(&runtime, || {
                            callback(&handle(&observation, &nested, &current, demand), relay)
                        });
                    },
                ) as _
            }),
        };
        let input = SubscribeInput {
            filters: observation.filters(),
            scope,
            accepted_staleness,
            groupable,
            close_on_eose,
            hooks,
        };
        let demand = match &ops.routing {
            Some(routing) => ops.subscriptions.subscribe(input, routing),
            None => ops.subscriptions.subscribe_unrouted(input),
        };
        let subscription = Subscription::of(observation, demand, nested, current);
        if closed {
            subscription.close();
        }
        subscription
    }
}

/// Runs `f` inside `runtime`, when there is one.
fn entered<R>(runtime: &Option<tokio::runtime::Handle>, f: impl FnOnce() -> R) -> R {
    let _guard = runtime.as_ref().map(tokio::runtime::Handle::enter);
    f()
}

struct SubscriptionOwner {
    observation: Arc<Observation>,
    demand: fava_subscriptions::RelayRequests,
    /// The queries the filters' fields started, shared by every handle of the operation.
    nested: Arc<NestedQueries>,
    /// Whether the observation has delivered the changes for the filters its inputs give now, and
    /// every query under them is current.
    current: Live<bool>,
}

/// A live event observation and the relay demand that supplies it, from
/// [`SubscribeBuilder::start`]. The handle the callbacks receive controls the same subscription.
pub struct Subscription {
    owner: Arc<SubscriptionOwner>,
}

impl Subscription {
    fn of(
        observation: Arc<Observation>,
        demand: fava_subscriptions::RelayRequests,
        nested: Arc<NestedQueries>,
        current: Live<bool>,
    ) -> Self {
        Self {
            owner: Arc::new(SubscriptionOwner {
                observation,
                demand,
                nested,
                current,
            }),
        }
    }

    /// Whether the set this subscription's callback fills reflects every input under its filters
    /// at this instant.
    pub(crate) fn current(&self) -> Live<bool> {
        self.owner.current.clone()
    }

    /// The relay demand this subscription opened, live. Keeping this handle keeps the demand
    /// open independently of the `Fava` handle that opened it.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.owner
            .demand
            .requests()
            .map(Arc::clone)
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Whether the observation's delivery stream is complete or dropped changes under
    /// backpressure.
    pub fn observation_state(&self) -> Live<ObservationState> {
        self.owner
            .observation
            .state()
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Initial relay-read progress for a subscription started with `close_on_eose`.
    pub fn backfill(&self) -> Live<Backfill> {
        self.owner
            .demand
            .backfill()
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Per-relay request error facts, live: each entry pairs a relay URL from [`Self::requests`]
    /// with its current error (`CLOSED` message or connection error), or `None` when healthy.
    /// Consumers apply their own error, absence, and cancellation policies on top of these facts.
    pub fn relay_errors(&self) -> Live<Vec<Arc<RelayReadError>>> {
        self.requests()
            .map(|requests| {
                requests
                    .iter()
                    .map(|request| {
                        let url = request.relay.url().clone();
                        request.progress.zip(&request.relay.connect_error()).map(
                            move |(progress, error)| {
                                let message = match &progress.state {
                                    ReqState::Closed(message) => Some(message.clone()),
                                    _ => error.as_ref().as_ref().map(ToString::to_string),
                                };
                                RelayReadError {
                                    url: url.clone(),
                                    message,
                                }
                            },
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .all()
    }

    /// The observation's effective filters, live independently of relay demand. They continue
    /// following their inputs after `close()`, while `stop()` ends the observation.
    pub fn filters(&self) -> Live<Vec<fava_primitives::FilterSnapshot>> {
        self.owner
            .observation
            .filters()
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Releases this subscription's relay demand now, even while a `requests()` value is still
    /// held: the relay REQs close and `requests()` reads empty and closed; a callback still queued
    /// is not called. The observation keeps delivering matching events that reach the
    /// event cache by other means (a publish, another subscription). Idempotent. See
    /// `fava_subscriptions::RelayRequests::close`.
    ///
    /// The queries in the filters' fields close too, and one a rebound field starts later starts
    /// closed.
    pub fn close(&self) {
        self.owner.demand.close();
        self.owner.nested.close();
    }

    /// Ends the subscription entirely: closes the relay demand like [`Self::close`] and the
    /// observation, so `on_change` is given no further change. Idempotent, and valid after
    /// `close()`. Dropping every holder of the subscription and `requests()` ends it the same way.
    pub fn stop(&self) {
        self.close();
        self.owner.observation.close();
        self.owner.nested.stop();
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_primitives::KIND_TEXT_NOTE;
    use fava_publications::PublicationRecord;
    use fava_test_support::TestAccount;
    use fava_transport_mock::MockTransport;

    fn cache() -> Arc<dyn EventCache> {
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ))
    }

    #[derive(Clone, Default)]
    pub(crate) struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

    pub(crate) fn memory_publication_store() -> MemoryStore {
        MemoryStore::default()
    }

    impl PublicationStore for MemoryStore {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|record| record.id != publication.id);
            records.push(publication.clone());
            Ok(())
        }
    }

    fn note_draft(author: PublicKey) -> Event {
        EventBuilder::new()
            .kind(KIND_TEXT_NOTE)
            .set_content("hello")
            .finalize(author)
            .unwrap()
    }

    #[tokio::test]
    async fn signing_uses_the_logged_in_signer() {
        let fava = quiet_fava();
        let account = TestAccount::new("alice");
        let public_key = account.public_key();
        fava.log_in(account.signer());

        let event = fava.sign(note_draft(public_key)).await.unwrap();

        assert_eq!(event.pubkey, public_key);
    }

    type Kept = Arc<Mutex<std::collections::HashMap<(PublicKey, PublicKey, String), String>>>;

    /// An encryption store in memory, shared with the test.
    #[derive(Clone, Default)]
    struct MemoryEncryptionStore(Kept);

    impl EncryptionStore for MemoryEncryptionStore {
        fn plaintext(
            &self,
            reader: PublicKey,
            peer: PublicKey,
            ciphertext: &str,
        ) -> Option<String> {
            let key = (reader, peer, ciphertext.to_owned());
            self.0.lock().unwrap().get(&key).cloned()
        }

        fn record(&self, reader: PublicKey, peer: PublicKey, ciphertext: &str, plaintext: &str) {
            let key = (reader, peer, ciphertext.to_owned());
            self.0.lock().unwrap().insert(key, plaintext.to_owned());
        }
    }

    async fn message(fava: &Fava, from: &TestAccount, to: PublicKey, text: &str) -> Event {
        fava.log_in(from.signer());
        let draft = EventBuilder::new()
            .kind(4)
            .tag_pubkey(to)
            .set_content(Encrypted::to(to, text));
        fava.sign(draft.encrypt(fava).await.unwrap()).await.unwrap()
    }

    #[tokio::test]
    async fn a_message_decrypts_for_its_recipient_and_its_author() {
        let fava = quiet_fava();
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        let sent = message(&fava, &alice, bob.public_key(), "hi bob").await;
        assert_eq!(sent.pubkey, alice.public_key());

        let as_alice = fava.decrypt(&sent).await.unwrap();
        assert_eq!(as_alice.plaintext, "hi bob");
        assert_eq!(as_alice.event, sent);
        fava.log_in(bob.signer());
        assert_eq!(fava.decrypt(&sent).await.unwrap().plaintext, "hi bob");
    }

    #[tokio::test]
    async fn content_to_self_is_authored_by_the_encrypting_key() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        fava.log_in(alice.signer());
        let draft = EventBuilder::new()
            .kind(30078)
            .pubkey(TestAccount::new("bob").public_key())
            .set_content(Encrypted::to_self("settings"));

        let signed = fava
            .sign(draft.encrypt(&fava).await.unwrap())
            .await
            .unwrap();

        assert_eq!(signed.pubkey, alice.public_key());
        assert_eq!(fava.decrypt(&signed).await.unwrap().plaintext, "settings");
    }

    #[tokio::test]
    async fn the_store_answers_before_the_signer_and_keeps_what_was_decrypted_or_encrypted() {
        let kept = MemoryEncryptionStore::default();
        let fava = Fava::builder(MemoryStore::default(), cache(), pool())
            .encryption_store(kept.clone())
            .build()
            .unwrap();
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        let sent = message(&fava, &alice, bob.public_key(), "hi bob").await;
        let by_alice = (alice.public_key(), bob.public_key(), sent.content.clone());
        assert_eq!(kept.0.lock().unwrap()[&by_alice], "hi bob");

        fava.log_in(bob.public_key());
        assert_eq!(fava.decrypt(&sent).await, Err(EncryptionError::NoSigner));
        fava.log_in(bob.signer());
        assert_eq!(fava.decrypt(&sent).await.unwrap().plaintext, "hi bob");
        let by_bob = (bob.public_key(), alice.public_key(), sent.content.clone());
        kept.0.lock().unwrap().insert(by_bob, "kept".to_owned());

        assert_eq!(fava.decrypt(&sent).await.unwrap().plaintext, "kept");
        fava.log_in(bob.public_key());
        assert_eq!(fava.decrypt(&sent).await.unwrap().plaintext, "kept");
    }

    #[tokio::test]
    async fn empty_content_decrypts_to_nothing_without_a_signer() {
        let fava = quiet_fava();
        let empty = note_draft(TestAccount::new("alice").public_key());
        let empty = Event {
            content: String::new(),
            ..empty
        };

        assert_eq!(fava.decrypt(&empty).await.unwrap().plaintext, "");
        assert_eq!(
            fava.encrypt(empty.pubkey, "x").await,
            Err(EncryptionError::NoSigner)
        );
    }

    #[tokio::test]
    async fn nobody_logged_in_or_a_read_only_session_cannot_sign() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice").public_key();

        assert_eq!(fava.sign(note_draft(alice)).await, Err(SignError::NoSigner));
        fava.log_in(alice);
        assert_eq!(fava.sign(note_draft(alice)).await, Err(SignError::NoSigner));
    }

    #[tokio::test]
    async fn a_builder_is_finalized_at_start_as_the_publishing_session() {
        let fava = quiet_fava();
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let publish = |builder: EventBuilder| fava.publish(builder).only_on_relays([relay.clone()]);
        let note = || {
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("hello")
        };
        let author = |id| fava.publication(id).unwrap().snapshot().record.event.pubkey;

        assert!(matches!(
            publish(note()).start(),
            Err(fava_publications::PublishError::NoSigner)
        ));
        let early = publish(note());
        fava.log_in(alice.signer());
        assert_eq!(author(early.start().unwrap()), alice.public_key());
        let as_bob = publish(note()).with_session(bob.signer()).start().unwrap();
        assert_eq!(author(as_bob), bob.public_key());
    }

    #[tokio::test]
    async fn an_event_is_published_as_it_is() {
        let fava = quiet_fava();
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        fava.log_in(alice.signer());
        let signed = bob.sign(note_draft(bob.public_key())).await;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();

        let owned = fava.publish(signed.clone()).only_on_relays([relay.clone()]);
        let shared = fava
            .publish(Arc::new(signed.clone()))
            .only_on_relays([relay]);
        for id in [owned.start().unwrap(), shared.start().unwrap()] {
            assert_eq!(
                *fava.publication(id).unwrap().snapshot().record.event,
                signed
            );
        }
    }

    fn key(scope: &Scope) -> Option<PublicKey> {
        scope.session().map(Session::public_key)
    }

    #[test]
    fn builders_resolve_the_session_when_they_start_and_a_chained_one_wins() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let event = Arc::new(note_draft(alice.public_key()));
        let subscribe = || fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE));

        let nobody = fava.publish(event.clone());
        assert_eq!(key(&nobody.settings.resolve(&nobody.ops.session)), None);
        // Resolution reads the session at the end, not when the builder was made.
        let early = fava.publish(event.clone());
        fava.log_in(alice.signer());
        assert_eq!(
            key(&early.settings.resolve(&early.ops.session)),
            Some(alice.public_key())
        );
        let late = subscribe();
        assert_eq!(
            key(&late.settings.resolve(&late.ops.session)),
            Some(alice.public_key())
        );

        let overridden = subscribe().with_session(bob.signer());
        let scope = overridden.settings.resolve(&overridden.ops.session);
        assert_eq!(key(&scope), Some(bob.public_key()));
        assert!(scope.signer().is_none());
        let pub_overridden = fava.publish(event.clone()).with_session(bob.signer());
        let scope = pub_overridden.settings.resolve(&pub_overridden.ops.session);
        assert_eq!(key(&scope), Some(bob.public_key()));
        assert!(scope.signer().is_some());
        let read_only = fava.publish(event).with_session(bob.public_key());
        let scope = read_only.settings.resolve(&read_only.ops.session);
        assert_eq!(key(&scope), Some(bob.public_key()));
        assert!(scope.signer().is_none());

        fava.log_out();
        let after = subscribe();
        assert_eq!(key(&after.settings.resolve(&after.ops.session)), None);
    }

    #[test]
    fn subscribe_builder_with_session_drops_ephemeral_signer_immediately() {
        let fava = quiet_fava();
        let ephemeral = TestAccount::new("builder-ephemeral").signer();
        let expected_key = ephemeral.public_key();
        let weak = Arc::downgrade(&ephemeral);
        let builder = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .with_session(ephemeral);
        assert_eq!(
            weak.strong_count(),
            0,
            "SubscribeBuilder::with_session must normalize to read-only and drop the signer immediately"
        );
        let scope = builder.settings.resolve(&builder.ops.session);
        assert_eq!(key(&scope), Some(expected_key));
        assert!(scope.signer().is_none());
        drop(builder);
    }

    #[test]
    fn only_on_relays_wins_over_on_relays_in_either_order() {
        let fava = quiet_fava();
        let url = |name: &str| RelayUrl::parse(&format!("wss://{name}.example")).unwrap();
        let (a, b) = (url("a"), url("b"));
        let filter = || Filter::new().kinds(KIND_TEXT_NOTE);

        for builder in [
            fava.subscribe(filter())
                .on_relays([a.clone()])
                .only_on_relays([b.clone()]),
            fava.subscribe(filter())
                .only_on_relays([b.clone()])
                .on_relays([a.clone()]),
        ] {
            let scope = builder.settings.resolve(&builder.ops.session);
            assert_eq!(scope.work_relays(), &BTreeSet::from([b.clone()]));
            assert_eq!(scope.exclusive_relays(), Some(&BTreeSet::from([b.clone()])));
            assert!(!scope.uses_routers());
        }

        let additive = fava.subscribe(filter()).on_relays([a.clone()]);
        let scope = additive.settings.resolve(&additive.ops.session);
        assert_eq!(scope.work_relays(), &BTreeSet::from([a]));
        assert!(scope.uses_routers());
        assert_eq!(scope.exclusive_relays(), None);

        let off = fava.subscribe(filter()).use_relays(false);
        assert!(!off.settings.resolve(&off.ops.session).uses_relays());
    }

    #[tokio::test]
    async fn current_pubkey_is_live_and_wakes_only_on_a_log_in_or_log_out_of_a_new_key() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let mut current = fava.current_pubkey();
        assert_eq!(*current.snapshot(), None);

        fava.log_in(alice.signer());
        current.changed().await.unwrap();
        assert_eq!(*current.snapshot(), Some(alice.public_key()));
        let revision = current.revision();

        // The same key again, as a signer or read-only, wakes nothing.
        fava.log_in(alice.signer());
        fava.log_in(alice.public_key());
        assert_eq!(current.revision(), revision);

        fava.log_in(bob.signer());
        current.changed().await.unwrap();
        assert_eq!(*current.snapshot(), Some(bob.public_key()));

        fava.log_out();
        current.changed().await.unwrap();
        assert_eq!(*current.snapshot(), None);
    }

    #[tokio::test]
    async fn can_sign_is_live_and_true_only_for_a_signer_session() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        let mut can_sign = fava.can_sign();
        assert!(!*can_sign.snapshot());

        fava.log_in(alice.public_key());
        assert!(!*can_sign.snapshot());

        fava.log_in(alice.signer());
        assert!(*can_sign.snapshot());

        fava.log_out();
        can_sign.changed().await.unwrap();
        assert!(!*can_sign.snapshot());
    }

    #[tokio::test]
    async fn log_in_signs_a_restored_unsigned_publication_and_log_out_takes_nothing_back() {
        let alice = TestAccount::new("alice");
        let store = MemoryStore::default();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = Arc::new(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .set_content("restored")
                .finalize(alice.public_key())
                .unwrap(),
        );
        let first = Fava::builder(store.clone(), cache(), pool())
            .build()
            .unwrap();
        first.log_in(alice.signer());
        let id = first
            .publish(unsigned)
            .only_on_relays([relay])
            .start()
            .unwrap();
        drop(first);

        let fava = Fava::builder(store, cache(), pool()).build().unwrap();
        let mut progress = fava.publication(id).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while progress.snapshot().signing_error.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert!(progress.snapshot().record.event.sig.is_none());

        fava.log_in(alice.signer());
        fava.log_in(alice.signer());
        fava.log_out();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while progress.snapshot().record.event.sig.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn local_subscription_receives_worker_updates_after_facade_is_dropped() {
        let fava = quiet_fava();
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .use_relays(false)
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        let producer = fava.inner.publications.clone();
        drop(fava);
        let event = TestAccount::new("alice").note("still observed", 1).await;
        let id = event.id;
        let target = RelayUrl::parse("wss://target.example").unwrap();
        producer
            .publish(event, Scope::default().with_exclusive_relays([target]))
            .unwrap();
        let change = tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(change.removed.is_empty());
        assert!(
            change
                .added_or_updated
                .iter()
                .map(|event| event.id)
                .eq([id])
        );
    }

    #[tokio::test]
    async fn subscriptions_open_counts_started_subscriptions_until_stopped_or_dropped() {
        let fava = quiet_fava();
        assert_eq!(fava.subscriptions_open(), 0);
        let (first, _first_changes) = local_subscription(&fava).await;
        let (second, _second_changes) = local_subscription(&fava).await;
        assert_eq!(fava.subscriptions_open(), 2);
        first.close();
        assert_eq!(fava.subscriptions_open(), 2);
        first.stop();
        assert_eq!(fava.subscriptions_open(), 1);
        drop(second);
        assert_eq!(fava.subscriptions_open(), 0);
    }

    #[tokio::test]
    async fn publish_uses_the_assembled_publications_owner() {
        let store = MemoryStore::default();
        let fava = Fava::builder(store.clone(), cache(), pool())
            .build()
            .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("hello", 1).await;
        let id = fava
            .publish(event)
            .only_on_relays([relay.clone()])
            .start()
            .unwrap();

        let stored = store.0.lock().unwrap().clone();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id, id);
        assert_eq!(stored[0].targets, BTreeSet::from([relay]));
    }

    async fn local_subscription(
        fava: &Fava,
    ) -> (
        Subscription,
        tokio::sync::mpsc::UnboundedReceiver<ObservationChange>,
    ) {
        let (output, received) = tokio::sync::mpsc::unbounded_channel();
        let subscription = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .use_relays(false)
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        (subscription, received)
    }

    pub(crate) fn quiet_fava() -> Fava {
        fava_with([])
    }

    fn pool() -> FavaRelayPoolsBuilder {
        FavaRelayPools::builder(Arc::new(MockTransport::new()))
    }

    #[test]
    fn a_callback_set_again_runs_beside_the_earlier_one_and_a_clone_keeps_both() {
        let fava = quiet_fava();
        let runs = Arc::new(Mutex::new(Vec::new()));
        let (first, second, third) = (Arc::clone(&runs), Arc::clone(&runs), Arc::clone(&runs));
        let builder = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .on_change(move |_| first.lock().unwrap().push(1))
            .on_change(move |_| second.lock().unwrap().push(2));
        let more = builder
            .clone()
            .on_change(move |_| third.lock().unwrap().push(3));
        (builder.on_change.expect("set"))(ObservationChange::default());
        assert_eq!(*runs.lock().unwrap(), [1, 2]);
        runs.lock().unwrap().clear();
        (more.on_change.expect("set"))(ObservationChange::default());
        assert_eq!(*runs.lock().unwrap(), [1, 2, 3]);
    }

    #[tokio::test]
    async fn a_published_event_reaches_a_subscription_and_a_query() {
        let fava = quiet_fava();
        let filter = Filter::new().kinds(KIND_TEXT_NOTE);
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava
            .subscribe(&filter)
            .use_relays(false)
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        let event = TestAccount::new("alice").note("forwarded", 1).await;
        let id = event.id;
        let target = RelayUrl::parse("wss://target.example").unwrap();
        fava.publish(event)
            .only_on_relays([target])
            .start()
            .unwrap();
        let change = tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(change.added_or_updated.iter().map(|e| e.id).eq([id]));
        assert!(
            fava.query(&filter)
                .get()
                .unwrap()
                .iter()
                .map(|e| e.id)
                .eq([id])
        );
        // Nothing was accepted by a relay, so a relay-admitting query holds nothing.
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        assert!(
            fava.query(&filter)
                .only_on_relays([relay])
                .get()
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn close_keeps_the_observation_and_stop_ends_it() {
        let fava = quiet_fava();
        let (subscription, mut received) = local_subscription(&fava).await;
        subscription.close();
        subscription.close();
        let first = TestAccount::new("alice").note("after close", 1).await;
        let first_id = first.id;
        let target = RelayUrl::parse("wss://target.example").unwrap();
        fava.publish(first)
            .only_on_relays([target.clone()])
            .start()
            .unwrap();
        let change = tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(change.removed.is_empty());
        assert!(
            change
                .added_or_updated
                .iter()
                .map(|event| event.id)
                .eq([first_id])
        );

        subscription.stop();
        subscription.stop();
        let second = TestAccount::new("alice").note("after stop", 2).await;
        fava.publish(second)
            .only_on_relays([target])
            .start()
            .unwrap();
        let next =
            tokio::time::timeout(std::time::Duration::from_millis(300), received.recv()).await;
        assert!(!matches!(next, Ok(Some(_))), "stop() ends delivery");
    }

    #[tokio::test]
    async fn publish_without_routers_or_explicit_relays_is_refused_with_no_delivery_path() {
        let fava = quiet_fava();
        let event = TestAccount::new("alice").note("nowhere", 1).await;
        assert!(matches!(
            fava.publish(event.clone()).start(),
            Err(fava_publications::PublishError::NoDeliveryPath)
        ));
        assert!(fava.publications().is_empty());
        assert!(
            fava.query(Filter::new().kinds(KIND_TEXT_NOTE))
                .get()
                .unwrap()
                .is_empty()
        );
    }

    #[derive(Clone, Default)]
    struct Marked(Arc<()>);
    impl Router for Marked {
        fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
            unreachable!("not opened in this test")
        }
    }

    fn fava_with(routers: impl IntoIterator<Item = PreparedRouter>) -> Fava {
        Fava::builder(MemoryStore::default(), cache(), pool())
            .routers(routers)
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn router_returns_the_installed_handle() {
        let installed = Marked::default();
        let handle = installed.clone();
        let fava = fava_with([PreparedRouter::new(move |_| handle.clone())]);
        let found = fava.router::<Marked>().expect("installed");
        assert!(Arc::ptr_eq(&found.0, &installed.0));
    }

    #[tokio::test]
    async fn a_prepared_router_builds_its_own_router_for_each_fava_it_is_listed_for() {
        let prepared = PreparedRouter::new(|_| Marked::default());
        let first = fava_with([prepared.clone()]);
        let second = fava_with([prepared]);

        let (one, two) = (
            first.router::<Marked>().expect("installed"),
            second.router::<Marked>().expect("installed"),
        );
        assert!(!Arc::ptr_eq(&one.0, &two.0));
    }

    #[tokio::test]
    async fn router_is_none_when_none_is_installed() {
        assert!(quiet_fava().router::<Marked>().is_none());
    }

    #[tokio::test]
    async fn router_context_subscribes_unrouted_and_creates_no_cycle() {
        #[derive(Clone)]
        struct HoldingRouter {
            ctx: RouterContext,
            opened: Arc<std::sync::atomic::AtomicUsize>,
        }
        impl Router for HoldingRouter {
            fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
                self.opened
                    .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                struct Work;
                impl fava_routing::RouterWork for Work {
                    fn routes(
                        &self,
                        _: &[fava_routing::Destination],
                    ) -> fava_routing::RouterObservation {
                        fava_routing::RouterObservation {
                            destinations: vec![fava_routing::Destination {
                                relay: RelayUrl::parse("wss://routed.example").unwrap(),
                                filters: Vec::new(),
                                covers: Default::default(),
                            }],
                            finished: true,
                        }
                    }
                }
                Box::new(Work)
            }
        }

        let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let held_sub = Arc::new(Mutex::new(None));
        let hold = Arc::clone(&held_sub);
        let opened_for_router = Arc::clone(&opened);
        let fava = fava_with([PreparedRouter::new(move |ctx| {
            // Even without `.use_relays(false)` or `.only_on_relays(...)`, RouterContext::subscribe
            // is structurally unrouted and never invokes FavaRouting.
            *hold.lock().unwrap() = Some(
                ctx.subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
                    .groupable(false)
                    .start(),
            );
            assert!(ctx.pool().relays().snapshot().is_empty());
            assert!(ctx.session().snapshot().is_none());
            assert!(ctx.events().query(&[], None).unwrap().is_empty());
            assert!(ctx.observations().query(&[], None).unwrap().is_empty());
            HoldingRouter {
                ctx: ctx.clone(),
                opened: Arc::clone(&opened_for_router),
            }
        })]);

        let router_sub = held_sub.lock().unwrap().take().unwrap();
        tokio::task::yield_now().await;
        assert!(router_sub.requests().snapshot().is_empty());
        assert_eq!(
            opened.load(std::sync::atomic::Ordering::Acquire),
            0,
            "RouterContext::subscribe must never invoke routing"
        );

        let router = fava.router::<HoldingRouter>().expect("installed");
        let _ = router.ctx.pool();
        drop(router_sub);
        drop(router);

        // Retaining RouterContext inside an installed router creates zero strong cycle on Fava.
        let weak_inner = Arc::downgrade(&fava.inner);
        drop(fava);
        assert!(
            weak_inner.upgrade().is_none(),
            "Fava::inner must drop immediately when a router holds RouterContext"
        );
    }

    #[tokio::test]
    async fn routers_run_in_the_order_listed_for_fava_subscriptions() {
        #[derive(Clone)]
        struct Named(&'static str);
        impl Router for Named {
            fn open(&self, _: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
                struct Work(&'static str);
                impl fava_routing::RouterWork for Work {
                    fn routes(
                        &self,
                        earlier: &[fava_routing::Destination],
                    ) -> fava_routing::RouterObservation {
                        let mut destinations = Vec::new();
                        if self.0 == "second" {
                            // Sees what the first picked.
                            assert_eq!(earlier.len(), 1);
                        }
                        destinations.push(fava_routing::Destination {
                            relay: RelayUrl::parse(&format!("wss://{}.example", self.0)).unwrap(),
                            filters: Vec::new(),
                            covers: Default::default(),
                        });
                        fava_routing::RouterObservation {
                            destinations,
                            finished: true,
                        }
                    }
                }
                Box::new(Work(self.0))
            }
        }
        let build_order = Arc::new(Mutex::new(Vec::new()));
        let first_order = Arc::clone(&build_order);
        let second_order = Arc::clone(&build_order);
        let fava = fava_with([
            PreparedRouter::new(move |_| {
                first_order.lock().unwrap().push("first");
                Named("first")
            }),
            PreparedRouter::new(move |_| {
                second_order.lock().unwrap().push("second");
                Named("second")
            }),
        ]);
        assert_eq!(*build_order.lock().unwrap(), vec!["first", "second"]);

        let subscription = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .groupable(false)
            .start();
        let mut requests = subscription.requests();
        let relays = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                let relays: Vec<_> = requests
                    .snapshot()
                    .iter()
                    .map(|request| request.relay.url().as_str().to_owned())
                    .collect();
                if relays.len() >= 2 {
                    return relays;
                }
                requests.changed().await.unwrap();
            }
        })
        .await
        .expect("subscription gets its routed relays in order");
        assert!(
            relays.iter().any(|url| url.contains("first.example")),
            "{relays:?}"
        );
        assert!(
            relays.iter().any(|url| url.contains("second.example")),
            "{relays:?}"
        );
        drop(fava);
    }

    #[tokio::test]
    async fn a_subscription_acquires_its_relay_without_installation() {
        let fava = quiet_fava();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();

        let subscription = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay.clone()])
            .start();

        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay.url(), &relay);
    }

    #[tokio::test]
    async fn builder_shares_recent_check_capacity_with_router_context_and_uses_encryption_store() {
        let kept = MemoryEncryptionStore::default();
        let transport = MockTransport::new();
        let captured = Arc::new(Mutex::new(None));
        let capture = Arc::clone(&captured);

        let fava = Fava::builder(
            MemoryStore::default(),
            cache(),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .encryption_store(kept.clone())
        .recent_check_capacity(NonZeroUsize::new(1).unwrap())
        .routers([PreparedRouter::new(move |ctx| {
            *capture.lock().unwrap() = Some(ctx.clone());
            Marked::default()
        })])
        .build()
        .unwrap();

        let router_ctx = captured
            .lock()
            .unwrap()
            .take()
            .expect("router captured a RouterContext clone");

        // Fava uses the immutable encryption store configured on FavaBuilder.
        let (alice, bob) = (TestAccount::new("alice"), TestAccount::new("bob"));
        let sent = message(&fava, &alice, bob.public_key(), "shared secret").await;
        let by_bob = (bob.public_key(), alice.public_key(), sent.content.clone());
        kept.0
            .lock()
            .unwrap()
            .insert(by_bob, "cached for bob".to_owned());
        fava.log_in(bob.public_key());
        assert_eq!(
            fava.decrypt(&sent).await.unwrap().plaintext,
            "cached for bob"
        );
        assert_eq!(
            router_ctx
                .session()
                .snapshot()
                .as_ref()
                .as_ref()
                .map(Session::public_key),
            Some(bob.public_key())
        );

        // Both Fava and RouterContext share the same recent-check memory sized to 1 entry:
        // checking `bob` via `router_ctx` evicts `alice`, so `fava` asks the relay again for
        // `alice` while skipping `bob`.
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let check = |ctx: &RouterContext, author: PublicKey| {
            let ctx = ctx.clone();
            let relay = relay.clone();
            async move {
                let sub = ctx
                    .subscribe(Filter::new().kinds(0).authors(author))
                    .only_on_relays([relay])
                    .start();
                let mut progress = sub.requests().snapshot()[0].progress.clone();
                tokio::time::timeout(std::time::Duration::from_secs(3), async {
                    while !progress.snapshot().eose {
                        progress.changed().await.unwrap();
                    }
                })
                .await
                .unwrap();
                sub.stop();
            }
        };
        check(&router_ctx, alice.public_key()).await;
        check(&router_ctx, bob.public_key()).await;

        let skipped_bob = fava
            .subscribe(Filter::new().kinds(0).authors(bob.public_key()))
            .only_on_relays([relay.clone()])
            .accepted_staleness(std::time::Duration::from_secs(3600))
            .start();
        assert!(
            skipped_bob.requests().snapshot().is_empty(),
            "bob's check from router_ctx is still in the shared 1-entry cache"
        );

        let evicted_alice = fava
            .subscribe(Filter::new().kinds(0).authors(alice.public_key()))
            .only_on_relays([relay])
            .accepted_staleness(std::time::Duration::from_secs(3600))
            .start();
        assert_eq!(
            evicted_alice.requests().snapshot().len(),
            1,
            "alice was evicted because the shared capacity is 1"
        );
    }

    #[tokio::test]
    async fn check_connections_delegates_to_pool_without_creating_demand() {
        let transport = MockTransport::new();
        let fava = Fava::builder(
            MemoryStore::default(),
            cache(),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .build()
        .unwrap();

        let url = RelayUrl::parse("wss://wake.example").unwrap();
        let idle_url = RelayUrl::parse("wss://idle.example").unwrap();
        let _idle = fava.pool().relay(idle_url.clone(), None);

        let sub = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([url.clone()])
            .start();
        let relay = fava.pool().relay(url.clone(), None);
        let mut conn = relay.connection();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while *conn.snapshot() != Connection::Connected {
                conn.changed().await.unwrap();
            }
        })
        .await
        .unwrap();

        assert_eq!(transport.relay(&url).liveness_checks(), 0);
        fava.check_connections();
        assert_eq!(transport.relay(&url).liveness_checks(), 1);
        assert_eq!(transport.relay(&idle_url).connects(), 0);
        sub.stop();
    }

    #[tokio::test]
    async fn dropping_fava_with_parked_publications_tears_down_runtime_and_preserves_json_store() {
        use fava_live::Changes;
        use fava_publications_store_json::JsonPublicationStore;
        use fava_routing::{Destination, RouteRequest, RouterObservation, RouterWork};

        struct TrackedPendingSigner {
            pubkey: PublicKey,
            token: Arc<()>,
        }
        impl Signer for TrackedPendingSigner {
            fn public_key(&self) -> PublicKey {
                self.pubkey
            }
            fn signature(
                &self,
                _: &Event,
            ) -> fava_signer::SignerFuture<fava_primitives::Signature> {
                let held = Arc::clone(&self.token);
                Box::pin(async move {
                    let _keep = held;
                    std::future::pending().await
                })
            }
        }

        struct UnfinishedRouter {
            token: Arc<()>,
            observation: Value<RouterObservation>,
        }
        struct UnfinishedWork {
            _token: Arc<()>,
            observation: Value<RouterObservation>,
        }
        impl Router for UnfinishedRouter {
            fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
                Box::new(UnfinishedWork {
                    _token: Arc::clone(&self.token),
                    observation: self.observation.clone(),
                })
            }
        }
        impl RouterWork for UnfinishedWork {
            fn routes(&self, _: &[Destination]) -> RouterObservation {
                self.observation.snapshot().as_ref().clone()
            }
            fn changes(&self) -> Option<Changes> {
                Some(self.observation.live().changes())
            }
        }

        let dir = std::env::temp_dir().join(format!("fava-drop-teardown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let alice = TestAccount::new("alice-drop");
        let silent_relay = RelayUrl::parse("wss://fava-drop-silent.example").unwrap();
        let accepted_relay = RelayUrl::parse("wss://fava-drop-accepted.example").unwrap();

        let transport_arc = Arc::new(MockTransport::new());
        transport_arc.relay(&silent_relay).silent(true);
        let transport_weak = Arc::downgrade(&transport_arc);
        let silent_mock = transport_arc.relay(&silent_relay);
        let transport_dyn: Arc<dyn fava_relay::Transport> = transport_arc.clone();

        let event_cache = cache();
        let cache_weak = Arc::downgrade(&event_cache);

        let router_token = Arc::new(());
        let router_weak = Arc::downgrade(&router_token);
        let router_obs = Value::new(RouterObservation {
            destinations: Vec::new(),
            finished: false,
        });
        let prepared_router = PreparedRouter::new(move |_| UnfinishedRouter {
            token: Arc::clone(&router_token),
            observation: router_obs.clone(),
        });

        let signer_token = Arc::new(());
        let signer_weak = Arc::downgrade(&signer_token);

        let fava = Fava::builder(
            JsonPublicationStore::new(&dir),
            Arc::clone(&event_cache),
            FavaRelayPools::builder(transport_dyn),
        )
        .routers([prepared_router])
        .build()
        .unwrap();
        let fava_inner_weak = Arc::downgrade(&fava.inner);

        let id_retrying = fava
            .publish(Arc::new(alice.note("retrying", 1).await))
            .only_on_relays([silent_relay.clone()])
            .start()
            .unwrap();
        let id_signing = fava
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("signing"),
            )
            .with_session(Session::Signer(Arc::new(TrackedPendingSigner {
                pubkey: alice.public_key(),
                token: signer_token,
            })))
            .only_on_relays([accepted_relay.clone()])
            .start()
            .unwrap();
        let id_routing = fava
            .publish(Arc::new(alice.note("routing", 2).await))
            .start()
            .unwrap();

        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while silent_mock.connects() == 0 {
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        drop(silent_mock);
        drop(event_cache);
        drop(transport_arc);
        drop(fava);

        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while fava_inner_weak.strong_count() > 0
                || router_weak.strong_count() > 0
                || signer_weak.strong_count() > 0
                || cache_weak.strong_count() > 0
                || transport_weak.strong_count() > 0
            {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("dropping Fava must release Fava, routing, signer, relay pool, and event store");

        // All three unfinished <id>.json files remain intact on disk with stopped == false.
        let persisted = JsonPublicationStore::new(&dir).load().unwrap();
        assert_eq!(persisted.len(), 3);
        for id in [id_retrying, id_signing, id_routing] {
            let record = persisted
                .iter()
                .find(|record| record.id == id)
                .expect("persisted record survives Fava drop");
            assert!(!record.stopped);
        }

        // Reopen Fava against the same JsonPublicationStore: publications() enumerates all three
        // and delivery resumes and completes cleanly.
        let reopened = Fava::builder(
            JsonPublicationStore::new(&dir),
            cache(),
            FavaRelayPools::builder(Arc::new(MockTransport::new())),
        )
        .build()
        .unwrap();
        let mut restored_ids: Vec<_> = reopened
            .publications()
            .into_iter()
            .map(|live| live.snapshot().record.id)
            .collect();
        restored_ids.sort();
        let mut expected_ids = vec![id_retrying, id_signing, id_routing];
        expected_ids.sort();
        assert_eq!(restored_ids, expected_ids);

        reopened.log_in(alice.signer());
        for id in [id_retrying, id_signing, id_routing] {
            let mut progress = reopened.publication(id).unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                while !progress.snapshot().record.is_terminal() {
                    progress.changed().await.unwrap();
                }
            })
            .await
            .unwrap();
            assert!(!progress.snapshot().record.stopped);
        }
        assert!(JsonPublicationStore::new(&dir).load().unwrap().is_empty());

        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn ephemeral_publish_and_subscribe_drop_signer_while_daemon_stays_logged_in() {
        let transport = MockTransport::new();
        let relay_url = RelayUrl::parse("wss://ephemeral-e2e.example").unwrap();
        let mock = transport.relay(&relay_url);
        mock.stepped(true);

        let fava = Fava::builder(
            MemoryStore::default(),
            cache(),
            FavaRelayPools::builder(Arc::new(transport.clone())),
        )
        .build()
        .unwrap();

        let daemon = TestAccount::new("daemon").signer();
        let weak_daemon = Arc::downgrade(&daemon);
        fava.log_in(daemon);
        assert!(weak_daemon.strong_count() >= 1);

        // Per-publish ephemeral signer drops immediately after signing even while relay is pending.
        let ephemeral_pub = TestAccount::new("ephemeral-pub").signer();
        let weak_pub = Arc::downgrade(&ephemeral_pub);
        let pub_id = fava
            .publish(
                EventBuilder::new()
                    .kind(KIND_TEXT_NOTE)
                    .set_content("ephemeral publish"),
            )
            .only_on_relays([relay_url.clone()])
            .with_session(ephemeral_pub)
            .start()
            .unwrap();

        let mut progress = fava.publication(pub_id).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while progress.snapshot().record.event.sig.is_none() {
                progress.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(
            weak_pub.strong_count(),
            0,
            "ephemeral publish signer must drop immediately after signing"
        );
        assert!(progress.snapshot().record.answers.is_empty());

        // Per-subscribe ephemeral signer drops immediately while subscription remains open.
        let ephemeral_sub = TestAccount::new("ephemeral-sub").signer();
        let weak_sub = Arc::downgrade(&ephemeral_sub);
        let sub = fava
            .subscribe(Filter::new().kinds(KIND_TEXT_NOTE))
            .only_on_relays([relay_url])
            .with_session(ephemeral_sub)
            .start();
        assert_eq!(
            weak_sub.strong_count(),
            0,
            "ephemeral subscribe signer must drop immediately while subscription stays open"
        );
        assert!(
            weak_daemon.strong_count() >= 1,
            "daemon signer remains logged in"
        );
        sub.stop();
        mock.disconnect();
    }
}
