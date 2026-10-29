//! Thin assembly. Domain owners retain their own state and operations.
#![doc = include_str!("../README.md")]

use std::sync::{Arc, Mutex};

use fava_event_builder::EventBuilder;
use fava_event_store::EventCache;
use fava_events::FavaEvents;
use fava_live::{Live, Value};
use fava_observations::{FavaObservations, Observation};
pub use fava_observations::{FilterInput, Items, ObservationChange, ObservationChangeCallback};
use fava_primitives::{Event, Filter, PublicKey, RelayUrl};
use fava_publications::{
    FavaPublications, PublicationId, PublicationState, PublicationStore, PublishError, StoreFailure,
};
use fava_relay::Transport;
use fava_relay_pools::FavaRelayPools;
use fava_routing::FavaRouting;
pub use fava_scope::{ResolvedScope, Scope, Setting};
pub use fava_signer::{SignError, Signer, SignerError};
use fava_subscriptions::FavaSubscriptions;
pub use fava_subscriptions::{Eose, RelayRequest, SubscribeOptions};

struct Inner {
    observations: FavaObservations,
    routing: FavaRouting,
    relays: FavaRelayPools,
    /// The default scope, including the default signer. Changes go through `apply_lock`.
    defaults: Value<ResolvedScope>,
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
    /// `signers` bind only the unsigned publications restored from `publication_store`, each by
    /// its event's author; one without a signer here waits with `SignerUnavailable`. They do not
    /// become the default signer (see [`apply`](Self::apply)).
    pub fn new(
        publication_store: impl PublicationStore,
        event_cache: Arc<dyn EventCache>,
        transport: Arc<dyn Transport>,
        signers: impl IntoIterator<Item = Arc<dyn Signer>>,
    ) -> Result<Self, StoreFailure> {
        let publications = FavaPublications::open(publication_store)?;
        let events = FavaEvents::new(event_cache);
        let observations = FavaObservations::new(events.clone());
        let records = events.event_callback();
        publications.on_event(Arc::clone(&records));
        publications.on_stop(events.stop_callback());
        let relays = FavaRelayPools::new(transport, records);
        let inner = Arc::new(Inner {
            observations,
            routing: FavaRouting::new(),
            relays: relays.clone(),
            defaults: Value::new(ResolvedScope::default()),
            apply_lock: Mutex::new(()),
        });
        let relay_for = {
            let relays = relays.clone();
            Arc::new(move |url: &RelayUrl, account| relays.relay(url.clone(), account))
        };
        let subscriptions = FavaSubscriptions::new(inner.routing.clone(), relay_for);
        let relay_for = move |url, account| relays.relay(url, account);
        publications.start_delivery(signers, inner.routing.clone(), relay_for);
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
    /// The shared relay registry, with lookup by URL and required account.
    pub fn relays(&self) -> FavaRelayPools {
        self.inner.relays.clone()
    }
    /// Changes the operation defaults every later `default()` and `scoped()` resolve against.
    /// Omitted fields in `scope` keep their current default. `Scope::new().with_signer(..)` is the
    /// one way to tell fava which signer to use by default.
    pub fn apply(&self, scope: Scope) {
        let _applying = self
            .inner
            .apply_lock
            .lock()
            .expect("Fava defaults lock poisoned");
        let mut resolved = (*self.inner.defaults.snapshot()).clone();
        resolved.apply(&scope);
        self.inner
            .defaults
            .set(resolved)
            .expect("Fava defaults stay open while Fava exists");
    }
    /// The current operation defaults, live: a switch of the default signer (or any other default)
    /// reaches whoever follows it, for example a query that follows the current account.
    pub fn defaults(&self) -> Live<ResolvedScope> {
        self.inner.defaults.live()
    }
    /// A handle whose operations use `scope` applied over the current defaults.
    pub fn scoped(&self, scope: Scope) -> Scoped {
        let mut resolved = (*self.inner.defaults.snapshot()).clone();
        resolved.apply(&scope);
        self.with_resolved(resolved)
    }
    /// A handle whose operations use the current defaults, with no override.
    pub fn default(&self) -> Scoped {
        self.with_resolved((*self.inner.defaults.snapshot()).clone())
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
    /// The known events matching any of `filters` under this scope's relay admission.
    /// Requests no relay work.
    pub fn query(&self, filters: &[Filter]) -> Vec<Arc<Event>> {
        self.observations
            .query(filters, self.scope.exclusive_relays())
    }
    /// Opens a live observation for `filter_input`, with relay demand on this scope's work
    /// relays (and routers' incremental destinations, unless an exclusive set was supplied).
    /// Initial events reach `on_change` before this returns; later added/updated events and
    /// removed IDs use the same callback, serialized per observation.
    pub fn subscribe(
        &self,
        filter_input: impl Into<FilterInput>,
        on_change: ObservationChangeCallback,
    ) -> Subscription {
        self.subscribe_with_options(filter_input, SubscribeOptions::default(), on_change)
    }
    /// Like [`Self::subscribe`], accepting recent relay checks: with
    /// `SubscribeOptions { accepted_staleness: Some(d) }` a relay is asked only for the authors
    /// of replaceable events not checked there within `d`. See
    /// `fava_subscriptions::FavaSubscriptions::subscribe_with_options`.
    pub fn subscribe_with_options(
        &self,
        filter_input: impl Into<FilterInput>,
        options: SubscribeOptions,
        on_change: ObservationChangeCallback,
    ) -> Subscription {
        let observation = self.observations.observe(
            filter_input,
            self.scope.exclusive_relays().cloned(),
            on_change,
        );
        let demand = self.subscriptions.subscribe_with_options(
            observation.filters(),
            self.scope.clone(),
            options,
        );
        Subscription {
            owner: Arc::new(SubscriptionOwner {
                observation,
                demand,
            }),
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
    /// This handle's account: who signs and publishes for its operations, `None` when the scope
    /// has none.
    pub fn account(&self) -> Option<PublicKey> {
        self.scope.account()
    }
    /// Starts publishing `event` to this scope's destinations: the exclusive set when supplied,
    /// otherwise `on_relays` plus routers' incremental picks. An unsigned event is signed by this
    /// scope's signer, which must be its author's: otherwise `PublishError::NoSigner` or
    /// `PublishError::SignerMismatch`. A signed event goes through this scope's account connection
    /// whoever authored it.
    pub fn publish(&self, event: Arc<Event>) -> Result<PublicationId, PublishError> {
        self.publications.publish(event, self.scope.clone())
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

struct SubscriptionOwner {
    observation: Observation,
    demand: fava_subscriptions::RelayRequests,
}

/// A live event observation and the relay demand that supplies it.
pub struct Subscription {
    owner: Arc<SubscriptionOwner>,
}

impl Subscription {
    /// The relay demand this subscription opened, live. Keeping this handle keeps the demand
    /// open independently of the `Scoped` or `Fava` handle that opened it.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.owner
            .demand
            .requests()
            .map(Arc::clone)
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Whether this subscription's relays have caught up, live: `Waiting` until every relay
    /// request has received EOSE (and while it holds none), `Received` then, and `Closed` with
    /// the relay and its message once a relay closes its request. The rule is
    /// `fava_subscriptions::RelayRequests::eose`'s. Keeping this value keeps the demand open like
    /// [`Self::requests`].
    pub fn eose(&self) -> Live<Eose> {
        self.owner
            .demand
            .eose()
            .map(Clone::clone)
            .keep_alive(Arc::clone(&self.owner))
    }

    /// Releases this subscription's relay demand now, even while a `requests()` or `eose()` value
    /// is still held: the relay REQs close, `requests()` reads empty and `eose()` reads
    /// `Waiting`, both closed. The observation keeps delivering matching events that reach the
    /// event cache by other means (a publish, another subscription). Idempotent. See
    /// `fava_subscriptions::RelayRequests::close`.
    pub fn close(&self) {
        self.owner.demand.close();
    }

    /// Ends the subscription entirely: closes the relay demand like [`Self::close`] and the
    /// observation, so `on_change` is given no further change. Idempotent, and valid after
    /// `close()`. Dropping every holder of the subscription, `requests()` and `eose()` ends it the
    /// same way.
    pub fn stop(&self) {
        self.close();
        self.owner.observation.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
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
            [],
        )
        .unwrap();
        let account = TestAccount::new("alice");
        let public_key = account.public_key();

        let event = fava
            .scoped(Scope::new().with_signer(account.signer()))
            .sign(
                EventBuilder::new()
                    .kind(Kind::TEXT_NOTE)
                    .content("hello")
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
            [],
        )
        .unwrap();
        let alice = TestAccount::new("alice").public_key();
        let event = EventBuilder::new()
            .kind(Kind::TEXT_NOTE)
            .content("hello")
            .finalize(alice)
            .unwrap();

        assert_eq!(fava.default().sign(event).await, Err(SignError::NoSigner));
    }

    #[test]
    fn scoped_account_reads_the_resolved_signer() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
            [],
        )
        .unwrap();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        assert_eq!(fava.default().account(), None);

        fava.apply(Scope::new().with_signer(alice.signer()));
        assert_eq!(fava.default().account(), Some(alice.public_key()));
        assert_eq!(
            fava.scoped(Scope::new()).account(),
            Some(alice.public_key())
        );

        let overridden = fava.scoped(Scope::new().with_signer(bob.signer()));
        assert_eq!(overridden.account(), Some(bob.public_key()));
        let cleared = fava.scoped(Scope::new().clear_signer());
        assert_eq!(cleared.account(), None);
        assert_eq!(fava.default().account(), Some(alice.public_key()));
    }

    #[tokio::test]
    async fn defaults_are_live_and_follow_a_switch_of_the_default_signer() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
            [],
        )
        .unwrap();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let mut defaults = fava.defaults();
        assert_eq!(defaults.snapshot().account(), None);

        fava.apply(Scope::new().with_signer(alice.signer()));
        defaults.changed().await.unwrap();
        assert_eq!(defaults.snapshot().account(), Some(alice.public_key()));

        fava.apply(Scope::new().with_signer(bob.signer()));
        defaults.changed().await.unwrap();
        assert_eq!(defaults.snapshot().account(), Some(bob.public_key()));
    }

    #[tokio::test]
    async fn local_subscription_receives_worker_updates_after_facade_is_dropped() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
            [],
        )
        .unwrap();
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava.scoped(Scope::new().with_use_relays(false)).subscribe(
            Filter::new().kind(Kind::TEXT_NOTE),
            Arc::new(move |change| {
                let _ = output.send(change);
            }),
        );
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
        let fava = Fava::new(store.clone(), cache(), Arc::new(UnavailableTransport), []).unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event = TestAccount::new("alice").note("hello", 1).await;
        let id = fava
            .scoped(Scope::new().with_exclusive_relays([relay.clone()]))
            .publish(Arc::new(event))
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
        let subscription = fava.scoped(Scope::new().with_use_relays(false)).subscribe(
            Filter::new().kind(Kind::TEXT_NOTE),
            Arc::new(move |change| {
                let _ = output.send(change);
            }),
        );
        (subscription, received)
    }

    fn quiet_fava() -> Fava {
        Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
            [],
        )
        .unwrap()
    }

    #[tokio::test]
    async fn close_keeps_the_observation_and_stop_ends_it() {
        let fava = quiet_fava();
        let (subscription, mut received) = local_subscription(&fava).await;
        let status = subscription.eose();
        subscription.close();
        subscription.close();
        let first = TestAccount::new("alice").note("after close", 1).await;
        let first_id = first.id;
        fava.default().publish(Arc::new(first)).unwrap();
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
        fava.default().publish(Arc::new(second)).unwrap();
        let next =
            tokio::time::timeout(std::time::Duration::from_millis(300), received.recv()).await;
        assert!(!matches!(next, Ok(Some(_))), "stop() ends delivery");
        drop(status);
    }

    #[tokio::test]
    async fn scoped_subscription_acquires_its_relay_without_installation() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
            [],
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();

        let subscription = fava
            .scoped(Scope::new().with_exclusive_relays([relay.clone()]))
            .subscribe(Filter::new().kind(Kind::TEXT_NOTE), Arc::new(|_| {}));

        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay.url(), &relay);
    }
}
