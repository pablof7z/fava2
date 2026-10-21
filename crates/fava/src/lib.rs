//! Thin assembly. Domain owners retain their own state and operations.
#![doc = include_str!("../README.md")]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_accounts::FavaAccounts;
use fava_event_model::{Event, EventRecord, EventRecordCallback};
use fava_event_store::EventCache;
use fava_events::FavaEvents;
use fava_live::{Capture, Live};
pub use fava_observations::FilterInput;
use fava_observations::{FavaObservations, Observation, Seed};
use fava_publications::{
    FavaPublications, PublicationId, PublicationRecord, PublicationStore, PublishError,
    StoreFailure,
};
use fava_relay::{Relay, ReqProgress, Transport};
use fava_routing::FavaRouting;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::FavaSubscriptions;
pub use fava_subscriptions::RelayRequest;
use nostr::prelude::{Filter, PublicKey, RelayUrl};

/// The relay registry, transport and record sink relay creation needs.
/// Held on its own, separate from the rest of `Inner`, so a `relay_for`
/// closure handed to `FavaSubscriptions`/`FavaPublications` can own exactly this and
/// nothing more: an infallible factory with no dependency on `Fava` itself
/// surviving.
struct RelayRegistry {
    transport: Arc<dyn Transport>,
    relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>>,
    records: EventRecordCallback,
}

struct Inner {
    accounts: FavaAccounts,
    events: FavaEvents,
    observations: FavaObservations,
    routing: FavaRouting,
    registry: Arc<RelayRegistry>,
    defaults: Mutex<ResolvedScope>,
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
    pub fn new(
        publication_store: impl PublicationStore,
        event_cache: Arc<dyn EventCache>,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, StoreFailure> {
        let observations = FavaObservations::new();
        let publications = FavaPublications::open(publication_store)?;
        let events = FavaEvents::new(
            publications.clone(),
            event_cache,
            observations.change_callback(),
        );
        let records = events.event_callback();
        publications.on_event(Arc::clone(&records));
        let registry = Arc::new(RelayRegistry {
            transport,
            relays: Mutex::new(BTreeMap::new()),
            records: Arc::clone(&records),
        });
        let inner = Arc::new(Inner {
            accounts: FavaAccounts::new(),
            events: events.clone(),
            observations,
            routing: FavaRouting::new(),
            registry: Arc::clone(&registry),
            defaults: Mutex::new(ResolvedScope::default()),
        });
        let relay_for = {
            let registry = Arc::clone(&registry);
            Arc::new(move |url: &RelayUrl, account| relay(&registry, url.clone(), account))
        };
        let subscriptions = FavaSubscriptions::new(inner.routing.clone(), relay_for);
        let relay_for = {
            let registry = Arc::clone(&registry);
            move |url, account| relay(&registry, url, account)
        };
        publications.start_delivery(inner.accounts.clone(), inner.routing.clone(), relay_for);
        Ok(Self {
            inner,
            subscriptions,
            publications,
        })
    }

    /// The shared accounts owner: add signers, select the active account, or inspect either.
    pub fn accounts(&self) -> FavaAccounts {
        self.inner.accounts.clone()
    }
    /// The shared routing owner. Install the app's routers on it once, after construction.
    pub fn routing(&self) -> FavaRouting {
        self.inner.routing.clone()
    }
    /// The relay identified by this exact URL and required account.
    pub fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay {
        relay(&self.inner.registry, url, required_account)
    }
    /// Changes the operation defaults every later `default()` and `scoped()` resolve against.
    /// Omitted fields in `scope` keep their current default.
    pub fn apply(&self, scope: Scope) {
        self.inner
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .apply(&scope);
    }
    /// A handle whose operations use `scope` applied over the current defaults.
    pub fn scoped(&self, scope: Scope) -> Scoped {
        let mut resolved = self
            .inner
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .clone();
        resolved.apply(&scope);
        Scoped {
            subscriptions: self.subscriptions.clone(),
            events: self.inner.events.clone(),
            observations: self.inner.observations.clone(),
            accounts: self.accounts(),
            publications: self.publications.clone(),
            scope: resolved,
        }
    }
    /// A handle whose operations use the current defaults, with no override.
    pub fn default(&self) -> Scoped {
        Scoped {
            subscriptions: self.subscriptions.clone(),
            events: self.inner.events.clone(),
            observations: self.inner.observations.clone(),
            accounts: self.accounts(),
            publications: self.publications.clone(),
            scope: self
                .inner
                .defaults
                .lock()
                .expect("Fava defaults lock poisoned")
                .clone(),
        }
    }
}

fn relay(registry: &RelayRegistry, url: RelayUrl, account: Option<PublicKey>) -> Relay {
    let mut relays = registry.relays.lock().expect("Fava relays lock poisoned");
    relays
        .entry((url.clone(), account))
        .or_insert_with(|| {
            Relay::new(
                url,
                Arc::clone(&registry.transport),
                registry.records.clone(),
            )
        })
        .clone()
}

/// A snapshot of configured operation context. All app operations enter here.
///
/// See the [crate-level example](crate) for `query`, `count`, `subscribe`, `sign`, `publish`
/// and `publication` used together in one flow.
#[derive(Clone)]
pub struct Scoped {
    subscriptions: FavaSubscriptions,
    events: FavaEvents,
    observations: FavaObservations,
    accounts: FavaAccounts,
    publications: FavaPublications,
    scope: ResolvedScope,
}
impl Scoped {
    /// The known events matching any of `filters` under this scope's relay admission.
    /// Requests no relay work.
    pub fn query(&self, filters: &[Filter]) -> Vec<Arc<Event>> {
        self.observations
            .query(filters, &self.seed(), self.scope.admitted_relays().as_ref())
    }
    /// The number of events `query` would return for `filters`, ignoring filter limits.
    pub fn count(&self, filters: &[Filter]) -> u64 {
        self.observations
            .count(filters, &self.seed(), self.scope.admitted_relays().as_ref())
    }
    /// Opens a live observation for `filter_input`, with relay demand on this scope's work
    /// relays (and routers' incremental destinations, unless an exclusive set was supplied).
    pub fn subscribe(&self, filter_input: impl Into<FilterInput>) -> Subscription {
        let observation =
            self.observations
                .observe(filter_input, self.seed(), self.scope.admitted_relays());
        let demand = self
            .subscriptions
            .subscribe(observation.filters(), self.scope.clone());
        Subscription {
            owner: Arc::new(SubscriptionOwner {
                observation,
                demand,
            }),
        }
    }
    /// Signs `event` with this scope's account.
    pub fn sign(
        &self,
        event: nostr::prelude::EventBuilder,
    ) -> Result<nostr::prelude::Event, fava_accounts::SignError> {
        self.accounts.sign(event, self.scope.account())
    }
    /// Starts publishing `record` to this scope's destinations: the exclusive set when supplied,
    /// otherwise `on_relays` plus routers' incremental picks.
    pub fn publish(&self, record: EventRecord) -> Result<PublicationId, PublishError> {
        self.publications.publish(record, self.scope.clone())
    }
    /// The current state of a publication started from any scope, by its id.
    pub fn publication(&self, id: PublicationId) -> Option<PublicationRecord> {
        self.publications.publication(id)
    }

    fn seed(&self) -> Seed {
        let events = self.events.clone();
        Arc::new(move |filters| events.query(filters))
    }
}

struct SubscriptionOwner {
    observation: Observation,
    demand: fava_subscriptions::RelayRequests,
}

/// One `Subscription::sample()` sample: event bodies, each relay's demand, and each
/// demand's progress as a live cursor paired with its current capture.
type SubscriptionSample = (
    Capture<Arc<[Arc<Event>]>>,
    Arc<[RelayRequest]>,
    Vec<(Live<ReqProgress>, Capture<ReqProgress>)>,
);

/// A live event observation and the relay demand that supplies it.
pub struct Subscription {
    owner: Arc<SubscriptionOwner>,
}

impl Subscription {
    /// The observation's matching event bodies, live. Keeping this handle keeps the observation
    /// open independently of the `Scoped` or `Fava` handle that opened it.
    pub fn events(&self) -> Live<Arc<[Arc<Event>]>> {
        self.owner
            .observation
            .events()
            .keep_alive(Arc::clone(&self.owner))
    }
    /// The relay demand this subscription opened, live. Keeping this handle keeps the demand
    /// open independently of the `Scoped` or `Fava` handle that opened it.
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>> {
        self.owner
            .demand
            .requests()
            .keep_alive(Arc::clone(&self.owner))
    }
    /// Samples observation results and relay progress from their independent owners.
    pub fn sample(&self) -> SubscriptionSample {
        let records = self.owner.observation.events().capture();
        let requests = (*self.owner.demand.requests().snapshot()).clone();
        let progress = requests
            .iter()
            .map(|request| {
                let live = request.progress.clone();
                let capture = live.capture();
                (live, capture)
            })
            .collect();
        (records, requests, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_accounts::Signer;
    use fava_event_model::Event;
    use fava_publications::PublicationRecord;
    use fava_relay::{BoxFuture, TransportError, TransportSession};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicU64, Ordering};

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

    struct DocumentCountingTransport(Arc<AtomicU64>);

    impl Transport for DocumentCountingTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test connection")) })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            let documents = Arc::clone(&self.0);
            Box::pin(async move {
                documents.fetch_add(1, Ordering::Relaxed);
                Err(TransportError::new("no test document"))
            })
        }
    }

    #[tokio::test]
    async fn relay_keeps_required_account_in_its_identity() {
        let documents = Arc::new(AtomicU64::new(0));
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(DocumentCountingTransport(Arc::clone(&documents))),
        )
        .unwrap();
        let url = RelayUrl::parse("wss://relay.example").unwrap();
        let mut unscoped = fava.relay(url.clone(), None).nip11();
        let mut required = fava.relay(url, Some(Keys::generate().public_key())).nip11();

        unscoped.changed().await.unwrap();
        required.changed().await.unwrap();
        assert_eq!(documents.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn scoped_signing_uses_the_assembled_accounts_owner() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let signer = Arc::new(LocalSigner::new(Keys::generate()));
        let public_key = signer.public_key();
        fava.accounts().add_signer(signer);
        fava.accounts().select_account(public_key).unwrap();

        let event = fava
            .default()
            .sign(EventBuilder::new(Kind::TextNote, "hello"))
            .unwrap();

        assert_eq!(event.pubkey, public_key);
    }

    #[tokio::test]
    async fn local_subscription_receives_worker_updates_after_facade_is_dropped() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let subscription = fava
            .scoped(Scope {
                sources: Sources {
                    use_relays: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            })
            .subscribe(Filter::new().kind(Kind::TextNote));
        let input = Arc::clone(&fava.inner.registry.records);
        let mut records = subscription.events();
        drop(fava);
        let event: Event = EventBuilder::new(Kind::TextNote, "still observed")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let id = event.id;
        input(EventRecord::new(Arc::new(event), BTreeMap::new()));
        tokio::time::timeout(std::time::Duration::from_secs(3), records.changed())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(records.snapshot()[0].id, id);
    }

    #[tokio::test]
    async fn scoped_publish_uses_the_assembled_publications_owner() {
        let store = MemoryStore::default();
        let fava = Fava::new(store.clone(), cache(), Arc::new(UnavailableTransport)).unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "hello")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let id = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .publish(EventRecord::new(Arc::new(event), BTreeMap::new()))
            .unwrap();

        let stored = store.0.lock().unwrap().clone();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id, id);
        assert_eq!(stored[0].targets, BTreeSet::from([relay]));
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
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .subscribe(Filter::new().kind(Kind::TextNote));

        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay, relay);
    }

    #[tokio::test]
    async fn relay_registry_keeps_accounts_separate_at_one_url() {
        let fava = Fava::new(
            MemoryStore::default(),
            cache(),
            Arc::new(UnavailableTransport),
        )
        .unwrap();
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let first = Keys::generate().public_key();
        let second = Keys::generate().public_key();

        relay(&fava.inner.registry, relay_url.clone(), Some(first));
        relay(&fava.inner.registry, relay_url, Some(second));

        assert_eq!(fava.inner.registry.relays.lock().unwrap().len(), 2);
    }
}
