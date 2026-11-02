//! Thin assembly. Domain owners retain their own state and operations.
#![doc = include_str!("../README.md")]

use std::sync::{Arc, Mutex};

pub use fava_event_builder::Draft;
use fava_event_builder::EventBuilder;
use fava_event_store::EventCache;
use fava_events::FavaEvents;
use fava_live::{Live, Value};
use fava_observations::{FavaObservations, Observation};
pub use fava_observations::{
    Filter, FilterInput, Items, ObservationChange, ObservationChangeCallback, Values,
};
use fava_primitives::{Event, PublicKey, RelayUrl};
use fava_publications::{
    FavaPublications, PublicationId, PublicationState, PublicationStore, PublishError, StoreFailure,
};
pub use fava_relay::ReqState;
use fava_relay::Transport;
use fava_relay_pools::FavaRelayPools;
use fava_routing::FavaRouting;
pub use fava_scope::{ResolvedScope, Scope, Session, Setting};
pub use fava_signer::{SignError, Signer, SignerError};
pub use fava_subscriptions::RelayRequest;
use fava_subscriptions::{FavaSubscriptions, Hooks, SubscribeInput};

struct Inner {
    observations: FavaObservations,
    routing: FavaRouting,
    relays: FavaRelayPools,
    /// The default scope's relay settings; its session is always none. Changes go through
    /// `apply_lock`.
    defaults: Value<ResolvedScope>,
    /// The logged-in session. Changes go through `apply_lock`.
    session: Value<Option<Session>>,
    /// The logged-in session's key. Set only when it changes, so it wakes only on log-in and
    /// log-out of a different key.
    current_pubkey: Value<Option<PublicKey>>,
    apply_lock: Mutex<()>,
}

/// Assembles existing owners and only forwards full relay records to fava-events.
#[derive(Clone)]
pub struct Fava {
    inner: Arc<Inner>,
    subscriptions: FavaSubscriptions,
    publications: FavaPublications,
}

impl Fava {
    /// Assembles the owners behind scoped reads, signing and publication.
    ///
    /// Nobody is logged in: unsigned publications restored from `publication_store` wait with
    /// `SignerUnavailable` until [`log_in`](Self::log_in) provides their author's signer.
    pub fn new(
        publication_store: impl PublicationStore,
        event_cache: Arc<dyn EventCache>,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, StoreFailure> {
        let publications = FavaPublications::open(publication_store)?;
        let events = FavaEvents::new(event_cache);
        let observations = FavaObservations::new(events.clone());
        let input = events.input();
        let settled = Arc::clone(&input.settled);
        publications.on_event(events.event_callback());
        publications.on_stop(events.stop_callback());
        let relays = FavaRelayPools::new(transport, input);
        let inner = Arc::new(Inner {
            observations,
            routing: FavaRouting::new(),
            relays: relays.clone(),
            defaults: Value::new(ResolvedScope::default()),
            session: Value::new(None),
            current_pubkey: Value::new(None),
            apply_lock: Mutex::new(()),
        });
        let relay_for = {
            let relays = relays.clone();
            Arc::new(move |url: &RelayUrl| relays.relay(url.clone()))
        };
        let subscriptions = FavaSubscriptions::new(inner.routing.clone(), relay_for, settled);
        let relay_for = move |url| relays.relay(url);
        publications.start_delivery(inner.routing.clone(), relay_for);
        Ok(Self {
            inner,
            subscriptions,
            publications,
        })
    }

    /// Sets how many recent relay checks subscriptions remember (default 100,000 keys). Call it
    /// right after construction: it starts an empty memory.
    #[must_use]
    pub fn with_recent_check_capacity(mut self, capacity: std::num::NonZeroUsize) -> Self {
        self.subscriptions = self.subscriptions.with_recent_check_capacity(capacity);
        self
    }

    /// The shared routing owner. Install the app's routers on it once, after construction.
    pub fn routing(&self) -> FavaRouting {
        self.inner.routing.clone()
    }
    /// The shared relay registry, with lookup by URL.
    pub fn relays(&self) -> FavaRelayPools {
        self.inner.relays.clone()
    }
    /// Changes the operation defaults every later `default()` and `scoped()` resolve against.
    /// Omitted fields in `scope` keep their current default. A session in `scope` is ignored:
    /// [`log_in`](Self::log_in) is the one door for the current session.
    pub fn apply(&self, scope: Scope) {
        let _applying = self
            .inner
            .apply_lock
            .lock()
            .expect("Fava defaults lock poisoned");
        let mut resolved = (*self.inner.defaults.snapshot()).clone();
        resolved.apply(&scope);
        resolved.apply(&Scope::new().clear_session());
        self.inner
            .defaults
            .set(resolved)
            .expect("Fava defaults stay open while Fava exists");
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
                .apply_lock
                .lock()
                .expect("Fava defaults lock poisoned");
            self.set_session(Some(session.clone()));
        }
        if let Session::Signer(signer) = session {
            self.publications.bind_signer(signer);
        }
    }
    /// Logs out. Nothing is taken back: a publication already bound to a signer keeps it and
    /// finishes.
    pub fn log_out(&self) {
        let _applying = self
            .inner
            .apply_lock
            .lock()
            .expect("Fava defaults lock poisoned");
        self.set_session(None);
    }
    /// The logged-in key, live. It wakes only when a log-in or log-out changes the key.
    pub fn current_pubkey(&self) -> Live<Option<PublicKey>> {
        self.inner.current_pubkey.live()
    }
    /// The current relay defaults, live. Their session is always none: the session is
    /// [`current_pubkey`](Self::current_pubkey).
    pub fn defaults(&self) -> Live<ResolvedScope> {
        self.inner.defaults.live()
    }
    /// A handle whose operations use `scope` applied over the current defaults and the
    /// logged-in session; a session in `scope` overrides the logged-in one for this handle.
    pub fn scoped(&self, scope: Scope) -> Scoped {
        let mut resolved = self.logged_in_defaults();
        resolved.apply(&scope);
        self.with_resolved(resolved)
    }
    /// A handle whose operations use the current defaults and the logged-in session.
    pub fn default(&self) -> Scoped {
        self.with_resolved(self.logged_in_defaults())
    }

    /// Callers hold `apply_lock`.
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

    fn logged_in_defaults(&self) -> ResolvedScope {
        let _reading = self
            .inner
            .apply_lock
            .lock()
            .expect("Fava defaults lock poisoned");
        let mut resolved = (*self.inner.defaults.snapshot()).clone();
        if let Some(session) = &*self.inner.session.snapshot() {
            resolved.apply(&Scope::new().with_session(session.clone()));
        }
        resolved
    }

    /// `self.default().subscribe(filter_input)`.
    pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder {
        self.default().subscribe(filter_input)
    }
    /// `self.default().publish(event)`.
    pub fn publish(&self, event: Arc<Event>) -> PublishBuilder {
        self.default().publish(event)
    }

    fn with_resolved(&self, scope: ResolvedScope) -> Scoped {
        Scoped {
            subscriptions: self.subscriptions.clone(),
            observations: self.inner.observations.clone(),
            publications: self.publications.clone(),
            scope,
        }
    }
}

/// A snapshot of configured operation context. All app operations enter here.
///
/// See the [crate-level example](crate) for `query`, `subscribe`, `sign`, `publish`
/// and `publication` used together in one flow.
#[derive(Clone)]
pub struct Scoped {
    subscriptions: FavaSubscriptions,
    observations: FavaObservations,
    publications: FavaPublications,
    scope: ResolvedScope,
}
impl Scoped {
    /// A handle whose operations use `scope` applied over this handle's scope: a layer on top of
    /// what this handle already carries, as [`Fava::scoped`] layers one over the defaults.
    pub fn scoped(&self, scope: Scope) -> Self {
        let mut resolved = self.scope.clone();
        resolved.apply(&scope);
        Self {
            scope: resolved,
            ..self.clone()
        }
    }
    /// The known events matching any of `filters` now, under this scope's relay admission. A live
    /// filter is read once. Requests no relay work.
    pub fn query(&self, filters: impl Into<FilterInput>) -> Vec<Arc<Event>> {
        self.observations.query(
            &filters.into().filters().snapshot(),
            self.scope.exclusive_relays(),
        )
    }
    /// Begins a live observation of `filter_input`, with relay demand on this scope's work relays
    /// (and routers' incremental destinations, unless an exclusive set was supplied). Nothing
    /// takes effect until [`SubscribeBuilder::start`].
    pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> SubscribeBuilder {
        SubscribeBuilder {
            scoped: self.clone(),
            filter_input: filter_input.into(),
            on_change: None,
            on_event_seen: None,
            on_eose: None,
            on_closed: None,
            on_skipped: None,
            accepted_staleness: None,
            groupable: true,
            skip_cache: false,
        }
    }
    /// Asks this scope's signer to finalize and sign `draft` ([`Signer::sign`]) and returns the
    /// signed event. An `Event` or `&Event` becomes a fresh draft: its author, creation time, id
    /// and signature are replaced. A scope without a signer fails with `SignError::NoSigner`. An
    /// offline remote signer keeps the future pending; dropping it abandons the request.
    pub fn sign(
        &self,
        draft: impl Into<EventBuilder>,
    ) -> impl std::future::Future<Output = Result<Event, SignError>> + Send + 'static {
        let signing = self.scope.signer().map(|signer| signer.sign(draft));
        async move { signing.ok_or(SignError::NoSigner)?.await }
    }
    /// This handle's signer, `None` when the scope has none (a read-only scope). Its
    /// `public_key()` is the session's key; its `nip04()` and `nip44()` are the encryption parts,
    /// when it has them.
    pub fn signer(&self) -> Option<&Arc<dyn Signer>> {
        self.scope.signer()
    }
    /// This handle's session: who its operations run as, `None` when the scope has none. A
    /// read-only session has a key and no signer.
    pub fn session(&self) -> Option<Session> {
        self.scope.session().cloned()
    }
    /// Begins publishing `event`. Nothing is sent until [`PublishBuilder::start`].
    pub fn publish(&self, event: Arc<Event>) -> PublishBuilder {
        PublishBuilder {
            publications: self.publications.clone(),
            scope: self.scope.clone(),
            event,
        }
    }
    /// The current state of a publication started from any scope, by its id.
    pub fn publication(&self, id: PublicationId) -> Option<Live<PublicationState>> {
        self.publications.publication(id)
    }

    /// Stops this publication's remaining delivery work, retaining its readable progress.
    pub fn stop_publication(
        &self,
        id: PublicationId,
    ) -> Result<(), fava_publications::StoreFailure> {
        self.publications.stop(id)
    }
}

/// A publication being described. Nothing is published until [`start`](Self::start).
#[derive(Clone)]
#[must_use = "a publication does nothing until `.start()`"]
pub struct PublishBuilder {
    publications: FavaPublications,
    scope: ResolvedScope,
    event: Arc<Event>,
}

impl PublishBuilder {
    /// Starts publishing to the scope's destinations: the exclusive set when supplied, otherwise
    /// `on_relays` plus routers' incremental picks. An unsigned event is signed by the scope's
    /// signer, which must be its author's: otherwise `PublishError::NoSigner` or
    /// `PublishError::SignerMismatch`. A signed event is published as the scope's session whoever
    /// authored it.
    pub fn start(self) -> Result<PublicationId, PublishError> {
        self.publications.publish(self.event, self.scope)
    }
}

type SeenHook =Arc<dyn Fn(&Arc<Event>, &RelayUrl) + Send + Sync>;
type RelayHook = Arc<dyn Fn(&Subscription, &RelayUrl) + Send + Sync>;
type ClosedHook = Arc<dyn Fn(&Subscription, &RelayUrl, &str) + Send + Sync>;

/// A subscription being described. Nothing takes effect until [`start`](Self::start): no
/// observation opens, no relay is asked, no callback can run.
///
/// Every callback runs on the event worker, in one order: each after the event it concerns was
/// handled, and `on_eose` after that relay's answer reached `on_change`. A callback may call
/// [`Scoped::subscribe`] and [`Subscription::close`]; it runs inside the Tokio runtime that was
/// current at `start`, if any. A callback that never returns stalls every callback and every
/// event behind it.
///
/// A callback set again does not replace the earlier one: both run, in the order they were set.
/// The builder is `Clone`, so one description can be started several times or handed to a reader
/// (such as `fava-feed`) that starts subscriptions of its own beside the callbacks it finds.
///
/// ```no_run
/// # use fava::{Fava, Scope};
/// # use fava::Filter;
/// # fn demo(fava: Fava, filter: Filter) {
/// let subscription = fava
///     .default()
///     .subscribe(filter)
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
#[must_use = "a subscription does nothing until `.start()`"]
pub struct SubscribeBuilder {
    scoped: Scoped,
    filter_input: FilterInput,
    on_change: Option<ObservationChangeCallback>,
    on_event_seen: Option<SeenHook>,
    on_eose: Option<RelayHook>,
    on_closed: Option<ClosedHook>,
    on_skipped: Option<RelayHook>,
    accepted_staleness: Option<std::time::Duration>,
    groupable: bool,
    skip_cache: bool,
}

impl SubscribeBuilder {
    /// The same description with `scope` applied over its handle's scope, as
    /// [`Scoped::scoped`] layers one, callbacks and settings kept.
    pub fn scoped(mut self, scope: Scope) -> Self {
        self.scoped = self.scoped.scoped(scope);
        self
    }

    /// The filters the subscription reads.
    pub fn filter_input(&self) -> &FilterInput {
        &self.filter_input
    }

    /// The same description reading `filter_input`, callbacks and settings kept.
    pub fn with_filters(mut self, filter_input: impl Into<FilterInput>) -> Self {
        self.filter_input = filter_input.into();
        self
    }

    /// Receives the events the observation selects: the initial ones before [`start`](Self::start)
    /// returns, later added or updated events and removed ids afterwards, serialized.
    pub fn on_change(
        mut self,
        callback: impl Fn(ObservationChange) + Send + Sync + 'static,
    ) -> Self {
        self.on_change = Some(match self.on_change.take() {
            Some(earlier) => Arc::new(move |change: ObservationChange| {
                earlier(change.clone());
                callback(change);
            }),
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
    /// the first request on. The returned handle is the one the callbacks receive.
    pub fn start(self) -> Subscription {
        let Self {
            scoped,
            filter_input,
            on_change,
            on_event_seen,
            on_eose,
            on_closed,
            on_skipped,
            accepted_staleness,
            groupable,
            skip_cache,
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
            None => Arc::new(|_| {}),
        };
        let observation = Arc::new(scoped.observations.observe(
            filter_input,
            scoped.scope.exclusive_relays().cloned(),
            !skip_cache,
            on_change,
        ));
        // A hook gets the handle by joining the observation to the demand it is called with.
        let handle = |observation: &Arc<Observation>,
                      demand: &fava_subscriptions::RelayRequests| {
            Subscription::of(Arc::clone(observation), demand.clone())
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
                let (runtime, observation) = (runtime.clone(), Arc::clone(&observation));
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests, relay: &RelayUrl| {
                        entered(&runtime, || callback(&handle(&observation, demand), relay));
                    },
                ) as _
            }),
            on_closed: on_closed.map(|callback| {
                let (runtime, observation) = (runtime.clone(), Arc::clone(&observation));
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests,
                          relay: &RelayUrl,
                          message: &str| {
                        entered(&runtime, || {
                            callback(&handle(&observation, demand), relay, message);
                        });
                    },
                ) as _
            }),
            on_skipped: on_skipped.map(|callback| {
                let (runtime, observation) = (runtime.clone(), Arc::clone(&observation));
                Arc::new(
                    move |demand: &fava_subscriptions::RelayRequests, relay: &RelayUrl| {
                        entered(&runtime, || callback(&handle(&observation, demand), relay));
                    },
                ) as _
            }),
        };
        let demand = scoped.subscriptions.subscribe(SubscribeInput {
            filters: observation.filters(),
            scope: scoped.scope.clone(),
            accepted_staleness,
            groupable,
            hooks,
        });
        Subscription::of(observation, demand)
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
}

/// A live event observation and the relay demand that supplies it, from
/// [`SubscribeBuilder::start`]. The handle the callbacks receive controls the same subscription.
pub struct Subscription {
    owner: Arc<SubscriptionOwner>,
}

impl Subscription {
    fn of(observation: Arc<Observation>, demand: fava_subscriptions::RelayRequests) -> Self {
        Self {
            owner: Arc::new(SubscriptionOwner {
                observation,
                demand,
            }),
        }
    }

    /// The relay demand this subscription opened, live. Keeping this handle keeps the demand
    /// open independently of the `Scoped` or `Fava` handle that opened it.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.owner
            .demand
            .requests()
            .map(Arc::clone)
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Releases this subscription's relay demand now, even while a `requests()` value is still
    /// held: the relay REQs close and `requests()` reads empty and closed; a callback still queued
    /// is not called. The observation keeps delivering matching events that reach the
    /// event cache by other means (a publish, another subscription). Idempotent. See
    /// `fava_subscriptions::RelayRequests::close`.
    pub fn close(&self) {
        self.owner.demand.close();
    }

    /// Ends the subscription entirely: closes the relay demand like [`Self::close`] and the
    /// observation, so `on_change` is given no further change. Idempotent, and valid after
    /// `close()`. Dropping every holder of the subscription and `requests()` ends it the same way.
    pub fn stop(&self) {
        self.close();
        self.owner.observation.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::{Draft, EventBuilder};
    use fava_primitives::Kind;
    use fava_publications::PublicationRecord;
    use fava_relay::{BoxFuture, TransportError, TransportSession};
    use fava_test_support::TestAccount;
    use std::collections::BTreeSet;

    fn cache() -> Arc<dyn EventCache> {
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ))
    }

    #[derive(Clone, Default)]
    struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);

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

    struct UnavailableTransport;

    impl Transport for UnavailableTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test connection")) })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test document")) })
        }
    }

    #[tokio::test]
    async fn scoped_signing_uses_the_scopes_signer() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let account = TestAccount::new("alice");
        let public_key = account.public_key();

        let event = fava
            .scoped(Scope::new().with_session(account.signer()))
            .sign(
                EventBuilder::new()
                    .kind(Kind::TEXT_NOTE)
                    .set_content("hello")
                    .finalize(public_key)
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(event.pubkey, public_key);
    }

    #[tokio::test]
    async fn a_scope_without_a_signer_cannot_sign() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let alice = TestAccount::new("alice").public_key();
        let event = EventBuilder::new()
            .kind(Kind::TEXT_NOTE)
            .set_content("hello")
            .finalize(alice)
            .unwrap();

        assert_eq!(fava.default().sign(event).await, Err(SignError::NoSigner));
    }

    #[test]
    fn handles_resolve_the_logged_in_session() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let key = |scoped: Scoped| scoped.session().map(|session| session.public_key());
        assert_eq!(key(fava.default()), None);
        assert!(fava.default().signer().is_none());

        fava.log_in(alice.signer());
        assert_eq!(key(fava.default()), Some(alice.public_key()));
        assert_eq!(
            fava.default().signer().map(|signer| signer.public_key()),
            Some(alice.public_key())
        );
        assert_eq!(key(fava.scoped(Scope::new())), Some(alice.public_key()));

        let overridden = fava.scoped(Scope::new().with_session(bob.signer()));
        assert_eq!(key(overridden), Some(bob.public_key()));
        let read_only = fava.scoped(Scope::new().with_session(bob.public_key()));
        assert_eq!(key(read_only.clone()), Some(bob.public_key()));
        assert!(read_only.signer().is_none());
        assert_eq!(key(fava.scoped(Scope::new().clear_session())), None);
        assert_eq!(key(fava.default()), Some(alice.public_key()));

        fava.log_out();
        assert_eq!(key(fava.default()), None);
    }

    #[test]
    fn apply_ignores_a_session_so_log_in_is_the_one_door() {
        let fava = quiet_fava();
        let alice = TestAccount::new("alice");
        fava.apply(Scope::new().with_session(alice.signer()));
        assert!(fava.default().session().is_none());
        assert!(fava.defaults().snapshot().session().is_none());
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

        // The same key again, as a signer or read-only, and relay defaults, wake nothing.
        fava.log_in(alice.signer());
        fava.log_in(alice.public_key());
        fava.apply(Scope::new().with_use_relays(false));
        assert_eq!(current.revision(), revision);

        fava.log_in(bob.signer());
        current.changed().await.unwrap();
        assert_eq!(*current.snapshot(), Some(bob.public_key()));

        fava.log_out();
        current.changed().await.unwrap();
        assert_eq!(*current.snapshot(), None);
    }

    #[tokio::test]
    async fn log_in_signs_a_restored_unsigned_publication_and_log_out_takes_nothing_back() {
        let alice = TestAccount::new("alice");
        let store = MemoryStore::default();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = Arc::new(
            EventBuilder::new()
                .kind(Kind::TEXT_NOTE)
                .set_content("restored")
                .finalize(alice.public_key())
                .unwrap(),
        );
        let first = Fava::new(store.clone(), cache(), Arc::new(UnavailableTransport)).unwrap();
        first.log_in(alice.signer());
        let id = first
            .scoped(Scope::new().with_exclusive_relays([relay]))
            .publish(unsigned)
            .start()
            .unwrap();
        drop(first);

        let fava = Fava::new(store, cache(), Arc::new(UnavailableTransport)).unwrap();
        let mut progress = fava.default().publication(id).unwrap();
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
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava
            .scoped(Scope::new().with_use_relays(false))
            .subscribe(Filter::new().kinds(Kind::TEXT_NOTE))
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        let producer = fava.publications.clone();
        drop(fava);
        let event = TestAccount::new("alice").note("still observed", 1).await;
        let id = event.id;
        producer
            .publish(Arc::new(event), Default::default())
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
    async fn scoped_publish_uses_the_assembled_publications_owner() {
        let store = MemoryStore::default();
        let fava = Fava::new(store.clone(), cache(), Arc::new(UnavailableTransport)).unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("hello", 1).await;
        let id = fava
            .scoped(Scope::new().with_exclusive_relays([relay.clone()]))
            .publish(Arc::new(event))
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
            .scoped(Scope::new().with_use_relays(false))
            .subscribe(Filter::new().kinds(Kind::TEXT_NOTE))
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        (subscription, received)
    }

    fn quiet_fava() -> Fava {
        Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap()
    }

    #[test]
    fn a_callback_set_again_runs_beside_the_earlier_one_and_a_clone_keeps_both() {
        let fava = quiet_fava();
        let runs = Arc::new(Mutex::new(Vec::new()));
        let (first, second, third) = (Arc::clone(&runs), Arc::clone(&runs), Arc::clone(&runs));
        let builder = fava
            .default()
            .subscribe(Filter::new().kinds(Kind::TEXT_NOTE))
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
    async fn fava_subscribe_and_publish_forward_to_the_default_handle() {
        let fava = quiet_fava();
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava
            .subscribe(Filter::new().kinds(Kind::TEXT_NOTE))
            .on_change(move |change| {
                let _ = output.send(change);
            })
            .start();
        let event = TestAccount::new("alice").note("forwarded", 1).await;
        let id = event.id;
        fava.publish(Arc::new(event)).start().unwrap();
        let change = tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(change.added_or_updated.iter().map(|e| e.id).eq([id]));
    }

    #[tokio::test]
    async fn close_keeps_the_observation_and_stop_ends_it() {
        let fava = quiet_fava();
        let (subscription, mut received) = local_subscription(&fava).await;
        subscription.close();
        subscription.close();
        let first = TestAccount::new("alice").note("after close", 1).await;
        let first_id = first.id;
        fava.default().publish(Arc::new(first)).start().unwrap();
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
        fava.default().publish(Arc::new(second)).start().unwrap();
        let next =
            tokio::time::timeout(std::time::Duration::from_millis(300), received.recv()).await;
        assert!(!matches!(next, Ok(Some(_))), "stop() ends delivery");
    }

    #[tokio::test]
    async fn scoped_subscription_acquires_its_relay_without_installation() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();

        let subscription = fava
            .scoped(Scope::new().with_exclusive_relays([relay.clone()]))
            .subscribe(Filter::new().kinds(Kind::TEXT_NOTE))
            .start();

        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay.url(), &relay);
    }
}
