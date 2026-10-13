//! Thin assembly. Domain owners retain their own state and operations.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use fava_accounts::Accounts;
use fava_event_model::EventRecord;
use fava_events::Events;
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, Publications, PublishError, StoreFailure,
};
use fava_relay::{Relay, Transport};
use fava_routing::Routing;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
pub use fava_subscriptions::{Demand, Request, Subscription};
use nostr::prelude::{Filter, PublicKey, RelayUrl};
use tokio::sync::mpsc;

struct Inner {
    accounts: Accounts,
    events: Events,
    routing: Routing,
    transport: Arc<dyn Transport>,
    relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>>,
    records: mpsc::UnboundedSender<EventRecord>,
    defaults: Mutex<ResolvedScope>,
}

/// Assembles existing owners and only forwards full relay records to Events.
#[derive(Clone)]
pub struct Fava {
    inner: Arc<Inner>,
    subscriptions: Subscriptions,
    publications: Publications,
}

impl Fava {
    /// Assembles the read-only owners for applications with no signing or publication work.
    pub fn event_only() -> EventOnly {
        let events = Events::new();
        let subscriptions = Subscriptions::new(
            events.clone(),
            Routing::new(),
            Arc::new(|_: &RelayUrl, _: Option<PublicKey>| None),
        );
        let defaults = ResolvedScope::from(Scope {
            sources: Sources {
                relays: Some(false),
                ..Default::default()
            },
            ..Default::default()
        });
        EventOnly {
            events,
            subscriptions,
            defaults: Arc::new(Mutex::new(defaults)),
        }
    }

    /// Assembles the owners behind scoped reads, signing and publication.
    pub fn new(
        publication_store: impl PublicationStore,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, StoreFailure> {
        let (records, mut incoming) = mpsc::unbounded_channel();
        let events = Events::new();
        let inner = Arc::new(Inner {
            accounts: Accounts::new(),
            events: events.clone(),
            routing: Routing::new(),
            transport,
            relays: Mutex::new(BTreeMap::new()),
            records,
            defaults: Mutex::new(ResolvedScope::default()),
        });
        let relay_owner = {
            let inner = Arc::downgrade(&inner);
            Arc::new(move |url: &RelayUrl, account| {
                inner
                    .upgrade()
                    .map(|inner| relay(&inner, url.clone(), account))
            })
        };
        let subscriptions = Subscriptions::new(events.clone(), inner.routing.clone(), relay_owner);
        let relay_owner = {
            let inner = Arc::downgrade(&inner);
            move |url, account| {
                relay(
                    &inner
                        .upgrade()
                        .expect("publication delivery outlived its Fava owner"),
                    url,
                    account,
                )
            }
        };
        let publications = Publications::open_with_delivery(
            publication_store,
            inner.accounts.clone(),
            inner.routing.clone(),
            relay_owner,
            inner.records.clone(),
        )?;
        while let Ok(record) = incoming.try_recv() {
            events.update(record);
        }
        std::thread::spawn(move || {
            while let Some(record) = incoming.blocking_recv() {
                events.update(record);
            }
        });
        Ok(Self {
            inner,
            subscriptions,
            publications,
        })
    }

    pub fn accounts(&self) -> Accounts {
        self.inner.accounts.clone()
    }
    pub fn routing(&self) -> Routing {
        self.inner.routing.clone()
    }
    pub fn apply(&self, scope: Scope) {
        self.inner
            .defaults
            .lock()
            .expect("Fava defaults lock poisoned")
            .apply(&scope);
    }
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
            accounts: self.accounts(),
            publications: self.publications.clone(),
            scope: resolved,
        }
    }
    pub fn default(&self) -> Scoped {
        Scoped {
            subscriptions: self.subscriptions.clone(),
            events: self.inner.events.clone(),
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

fn relay(inner: &Arc<Inner>, url: RelayUrl, account: Option<PublicKey>) -> Relay {
    let mut relays = inner.relays.lock().expect("Fava relays lock poisoned");
    relays
        .entry((url.clone(), account))
        .or_insert_with(|| Relay::new(url, Arc::clone(&inner.transport), inner.records.clone()))
        .clone()
}

/// Read-only assembly with the same scoped/default operation path as [`Fava`].
#[derive(Clone)]
pub struct EventOnly {
    events: Events,
    subscriptions: Subscriptions,
    defaults: Arc<Mutex<ResolvedScope>>,
}

impl EventOnly {
    pub fn apply(&self, scope: Scope) {
        self.defaults
            .lock()
            .expect("Fava event-only defaults lock poisoned")
            .apply(&scope);
    }

    pub fn scoped(&self, scope: Scope) -> EventScoped {
        let mut resolved = self
            .defaults
            .lock()
            .expect("Fava event-only defaults lock poisoned")
            .clone();
        resolved.apply(&scope);
        EventScoped {
            subscriptions: self.subscriptions.clone(),
            events: self.events.clone(),
            scope: resolved,
        }
    }

    pub fn default(&self) -> EventScoped {
        EventScoped {
            subscriptions: self.subscriptions.clone(),
            events: self.events.clone(),
            scope: self
                .defaults
                .lock()
                .expect("Fava event-only defaults lock poisoned")
                .clone(),
        }
    }
}

/// Read-only scoped operations from [`EventOnly`].
#[derive(Clone)]
pub struct EventScoped {
    subscriptions: Subscriptions,
    events: Events,
    scope: ResolvedScope,
}

impl EventScoped {
    pub fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.events
            .query(filters, self.scope.cache(), self.scope.admitted_relays())
    }

    pub fn count(&self, filters: &[Filter]) -> u64 {
        self.events
            .count(filters, self.scope.cache(), self.scope.admitted_relays())
    }

    pub fn subscribe(&self, request: impl Into<Request>) -> Subscription {
        self.subscriptions.subscribe(request, self.scope.clone())
    }
}

/// A snapshot of configured operation context. All app operations enter here.
#[derive(Clone)]
pub struct Scoped {
    subscriptions: Subscriptions,
    events: Events,
    accounts: Accounts,
    publications: Publications,
    scope: ResolvedScope,
}
impl Scoped {
    pub fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.events
            .query(filters, self.scope.cache(), self.scope.admitted_relays())
    }
    pub fn count(&self, filters: &[Filter]) -> u64 {
        self.events
            .count(filters, self.scope.cache(), self.scope.admitted_relays())
    }
    pub fn subscribe(&self, request: impl Into<Request>) -> Subscription {
        self.subscriptions.subscribe(request, self.scope.clone())
    }
    pub fn sign(
        &self,
        event: nostr::prelude::EventBuilder,
    ) -> Result<nostr::prelude::Event, fava_accounts::SignError> {
        self.accounts.sign(event, self.scope.account())
    }
    pub fn publish(&self, record: EventRecord) -> Result<PublicationId, PublishError> {
        self.publications.publish(record, self.scope.clone())
    }
    pub fn publication(&self, id: PublicationId) -> Option<PublicationRecord> {
        self.publications.publication(id)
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
    }

    #[test]
    fn scoped_signing_uses_the_assembled_accounts_owner() {
        let fava = Fava::new(MemoryStore::default(), Arc::new(UnavailableTransport)).unwrap();
        let signer = Arc::new(LocalSigner::new(Keys::generate()));
        let public_key = signer.public_key();
        fava.accounts().add_signer(signer).unwrap();
        fava.accounts().select_account(public_key).unwrap();

        let event = fava
            .default()
            .sign(EventBuilder::new(Kind::TextNote, "hello"))
            .unwrap();

        assert_eq!(event.pubkey, public_key);
    }

    #[tokio::test]
    async fn scoped_publish_uses_the_assembled_publications_owner() {
        let store = MemoryStore::default();
        let fava = Fava::new(store.clone(), Arc::new(UnavailableTransport)).unwrap();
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
        let fava = Fava::new(MemoryStore::default(), Arc::new(UnavailableTransport)).unwrap();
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

        let demands = subscription.demands();
        assert_eq!(demands.len(), 1);
        assert_eq!(demands[0].relay, relay);
    }

    #[tokio::test]
    async fn relay_registry_keeps_accounts_separate_at_one_url() {
        let fava = Fava::new(MemoryStore::default(), Arc::new(UnavailableTransport)).unwrap();
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let first = Keys::generate().public_key();
        let second = Keys::generate().public_key();

        relay(&fava.inner, relay_url.clone(), Some(first));
        relay(&fava.inner, relay_url, Some(second));

        assert_eq!(fava.inner.relays.lock().unwrap().len(), 2);
    }

    #[test]
    fn event_only_keeps_reads_on_the_scoped_path() {
        assert_eq!(Fava::event_only().default().count(&[]), 0);
    }
}
