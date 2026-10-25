//! Thin assembly. Domain owners retain their own state and operations.
#![doc = include_str!("../README.md")]

use std::sync::{Arc, Mutex};

use fava_accounts::{FavaAccounts, SigningInput};
use fava_event_model::Event;
use fava_event_store::EventCache;
use fava_events::FavaEvents;
use fava_live::Live;
use fava_observations::{FavaObservations, Observation};
pub use fava_observations::{FilterInput, ObservationChange, ObservationChangeCallback};
use fava_publications::{
    FavaPublications, PublicationId, PublicationState, PublicationStore, PublishError, StoreFailure,
};
use fava_relay::Transport;
use fava_relay_pools::FavaRelayPools;
use fava_routing::FavaRouting;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::FavaSubscriptions;
pub use fava_subscriptions::RelayRequest;
use nostr::prelude::{Filter, RelayUrl};

struct Inner {
    accounts: FavaAccounts,
    observations: FavaObservations,
    routing: FavaRouting,
    relays: FavaRelayPools,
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
        let publications = FavaPublications::open(publication_store)?;
        let events = FavaEvents::new(event_cache);
        let observations = FavaObservations::new(events.clone());
        let records = events.event_callback();
        publications.on_event(Arc::clone(&records));
        publications.on_stop(events.stop_callback());
        let relays = FavaRelayPools::new(transport, records);
        let inner = Arc::new(Inner {
            accounts: FavaAccounts::new(),
            observations,
            routing: FavaRouting::new(),
            relays: relays.clone(),
            defaults: Mutex::new(ResolvedScope::default()),
        });
        let relay_for = {
            let relays = relays.clone();
            Arc::new(move |url: &RelayUrl, account| relays.relay(url.clone(), account))
        };
        let subscriptions = FavaSubscriptions::new(inner.routing.clone(), relay_for);
        let relay_for = move |url, account| relays.relay(url, account);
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
    /// The shared relay registry, with lookup by URL and required account.
    pub fn relays(&self) -> FavaRelayPools {
        self.inner.relays.clone()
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

/// A snapshot of configured operation context. All app operations enter here.
///
/// See the [crate-level example](crate) for `query`, `subscribe`, `sign`, `publish`
/// and `publication` used together in one flow.
#[derive(Clone)]
pub struct Scoped {
    subscriptions: FavaSubscriptions,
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
            .query(filters, self.scope.admitted_relays().as_ref())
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
        let observation =
            self.observations
                .observe(filter_input, self.scope.admitted_relays(), on_change);
        let demand = self
            .subscriptions
            .subscribe(observation.filters(), self.scope.clone());
        Subscription {
            owner: Arc::new(SubscriptionOwner {
                _observation: observation,
                demand,
            }),
        }
    }
    /// Fixes this builder's author under the scope, then awaits its signer and signature.
    pub fn sign(
        &self,
        event: nostr::prelude::EventBuilder,
    ) -> impl std::future::Future<Output = Result<nostr::prelude::Event, fava_accounts::SignError>>
    + Send
    + 'static {
        self.accounts.sign(SigningInput::Builder {
            builder: event,
            account: self.scope.account(),
        })
    }
    /// Starts publishing `event` to this scope's destinations: the exclusive set when supplied,
    /// otherwise `on_relays` plus routers' incremental picks.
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
    _observation: Observation,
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
            .keep_alive(Arc::clone(&self.owner))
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
    use std::collections::BTreeSet;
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
        let mut unscoped = fava.relays().relay(url.clone(), None).nip11();
        let mut required = fava
            .relays()
            .relay(url, Some(Keys::generate().public_key()))
            .nip11();

        unscoped.changed().await.unwrap();
        required.changed().await.unwrap();
        assert_eq!(documents.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn scoped_signing_uses_the_assembled_accounts_owner() {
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
            .await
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
        let (output, mut received) = tokio::sync::mpsc::unbounded_channel();
        let _subscription = fava
            .scoped(Scope {
                sources: Sources {
                    use_relays: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            })
            .subscribe(
                Filter::new().kind(Kind::TextNote),
                Arc::new(move |change| {
                    let _ = output.send(change);
                }),
            );
        let producer = fava.publications.clone();
        drop(fava);
        let event: Event = EventBuilder::new(Kind::TextNote, "still observed")
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let id = event.id;
        producer
            .publish(Arc::new(event), Default::default())
            .unwrap();
        let change = tokio::time::timeout(std::time::Duration::from_secs(3), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(change, ObservationChange::AddedOrUpdated(event) if event.id == id));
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
            .publish(Arc::new(event))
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
            .subscribe(Filter::new().kind(Kind::TextNote), Arc::new(|_| {}));

        let requests = subscription.requests().snapshot();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].relay, relay);
    }
}
