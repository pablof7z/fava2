//! Thin assembly. Domain owners retain their own state and operations.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use fava_accounts::Accounts;
use fava_event_model::EventRecord;
use fava_event_store::EventCache;
use fava_events::Events;
use fava_publications::{
    PublicationId, PublicationRecord, PublicationStore, Publications, PublishError, StoreFailure,
};
use fava_relay::{RecordSink, Relay, Transport};
use fava_routing::Routing;
pub use fava_scope::{ResolvedScope, Scope, Sources, Update};
use fava_subscriptions::Subscriptions;
pub use fava_subscriptions::{Demand, Request, Subscription};
use nostr::prelude::{Filter, PublicKey, RelayUrl};
use tokio::sync::{mpsc, oneshot, watch};

enum RecordMessage {
    Record(EventRecord),
    Drain(oneshot::Sender<()>),
    Stop,
}

struct Inner {
    accounts: Accounts,
    events: Events,
    routing: Routing,
    transport: Arc<dyn Transport>,
    relays: Mutex<BTreeMap<(RelayUrl, Option<PublicKey>), Relay>>,
    records: RecordSink,
    record_control: mpsc::UnboundedSender<RecordMessage>,
    record_thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    defaults: Mutex<ResolvedScope>,
    closed: AtomicBool,
    shutdown: Mutex<Option<watch::Receiver<bool>>>,
    shutdown_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

/// Assembles existing owners and only forwards full relay records to Events.
#[derive(Clone)]
pub struct Fava {
    inner: Arc<Inner>,
    subscriptions: Subscriptions,
    publications: Publications,
}

impl Fava {
    /// Assembles the owners behind scoped reads, signing and publication.
    pub fn new(
        publication_store: impl PublicationStore,
        event_cache: Option<Arc<dyn EventCache>>,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, StoreFailure> {
        let (record_control, mut incoming) = mpsc::unbounded_channel();
        let records: RecordSink = {
            let record_control = record_control.clone();
            Arc::new(move |record| {
                let _ = record_control.send(RecordMessage::Record(record));
            })
        };
        let events = Events::new(event_cache);
        let inner = Arc::new(Inner {
            accounts: Accounts::new(),
            events: events.clone(),
            routing: Routing::new(),
            transport,
            relays: Mutex::new(BTreeMap::new()),
            records: Arc::clone(&records),
            record_control,
            record_thread: Mutex::new(None),
            defaults: Mutex::new(ResolvedScope::default()),
            closed: AtomicBool::new(false),
            shutdown: Mutex::new(None),
            shutdown_task: Mutex::new(None),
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
            Arc::clone(&inner.records),
        )?;
        let record_thread = std::thread::spawn(move || {
            while let Some(message) = incoming.blocking_recv() {
                match message {
                    RecordMessage::Record(record) => events.update(record),
                    RecordMessage::Drain(done) => {
                        while let Ok(message) = incoming.try_recv() {
                            if let RecordMessage::Record(record) = message {
                                events.update(record);
                            }
                        }
                        let _ = done.send(());
                    }
                    RecordMessage::Stop => return,
                }
            }
        });
        *inner
            .record_thread
            .lock()
            .expect("Fava record thread lock poisoned") = Some(record_thread);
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
    /// The relay identified by this exact URL and required account.
    pub fn relay(&self, url: RelayUrl, required_account: Option<PublicKey>) -> Relay {
        relay(&self.inner, url, required_account)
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

    /// Stops the assembled owners. Calling it closes admission immediately;
    /// awaiting it confirms all owner work has ended.
    pub fn shutdown(&self) -> impl std::future::Future<Output = ()> + Send + 'static + use<> {
        let inner = Arc::clone(&self.inner);
        let subscriptions = self.subscriptions.clone();
        let publications = self.publications.clone();
        let (mut complete, starter) = {
            let mut shutdown = inner.shutdown.lock().expect("Fava shutdown lock poisoned");
            if let Some(complete) = shutdown.as_ref() {
                (complete.clone(), None)
            } else {
                let (done, complete) = watch::channel(false);
                *shutdown = Some(complete.clone());
                (complete, Some(done))
            }
        };
        if let Some(done) = starter {
            // Admission closes when shutdown is called. The returned future
            // only owns completion of work that has already been stopped.
            inner.closed.store(true, Ordering::Release);
            let publication_stop = publications.shutdown();
            let subscription_stop = subscriptions.shutdown();
            let relays = inner
                .relays
                .lock()
                .expect("Fava relays lock poisoned")
                .values()
                .cloned()
                .collect::<Vec<_>>();
            let relay_stops = relays
                .into_iter()
                .map(|relay| relay.shutdown())
                .collect::<Vec<_>>();
            let routing_stop = inner.routing.shutdown();
            let accounts_stop = inner.accounts.shutdown();
            let task_inner = Arc::clone(&inner);
            let task = tokio::spawn(async move {
                publication_stop.await;
                subscription_stop.await;
                for relay in relay_stops {
                    relay.await;
                }
                routing_stop.await;
                accounts_stop.await;
                let (drained, drain_complete) = oneshot::channel();
                let _ = task_inner
                    .record_control
                    .send(RecordMessage::Drain(drained));
                let _ = drain_complete.await;
                let _ = task_inner.record_control.send(RecordMessage::Stop);
                if let Some(record_thread) = task_inner
                    .record_thread
                    .lock()
                    .expect("Fava record thread lock poisoned")
                    .take()
                {
                    record_thread.join().expect("Fava record thread panicked");
                }
                // No producer is left. Events keeps its admitted records and closes
                // retained signals without waiting on cache persistence.
                task_inner.events.shutdown();
                done.send_replace(true);
            });
            *inner
                .shutdown_task
                .lock()
                .expect("Fava shutdown task lock poisoned") = Some(task);
        }
        async move {
            while !*complete.borrow() {
                complete
                    .changed()
                    .await
                    .expect("Fava shutdown task ended before completion");
            }
        }
    }
}

fn relay(inner: &Arc<Inner>, url: RelayUrl, account: Option<PublicKey>) -> Relay {
    let mut relays = inner.relays.lock().expect("Fava relays lock poisoned");
    if inner.closed.load(Ordering::Acquire) {
        if let Some(relay) = relays.get(&(url.clone(), account)) {
            return relay.clone();
        }
        panic!("relay requested after Fava shutdown");
    }
    relays
        .entry((url.clone(), account))
        .or_insert_with(|| Relay::new(url, Arc::clone(&inner.transport), inner.records.clone()))
        .clone()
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
    use fava_relay::{BoxFuture, OutboundFrame, TransportError, TransportSession, TransportWriter};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicU64, Ordering};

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

    #[derive(Clone)]
    struct ControlledTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test writer closed")) })
        }
    }

    impl Transport for ControlledTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, connected) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport closed"))?;
                connected
                    .await
                    .map_err(|_| TransportError::new("test connection dropped"))
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Err(TransportError::new("no test document")) })
        }
    }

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
            None,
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
        let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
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
        let fava = Fava::new(store.clone(), None, Arc::new(UnavailableTransport)).unwrap();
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
        let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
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

        let demands = subscription.demands().snapshot();
        assert_eq!(demands.len(), 1);
        assert_eq!(demands[0].relay, relay);
    }

    #[tokio::test]
    async fn relay_registry_keeps_accounts_separate_at_one_url() {
        let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let first = Keys::generate().public_key();
        let second = Keys::generate().public_key();

        relay(&fava.inner, relay_url.clone(), Some(first));
        relay(&fava.inner, relay_url, Some(second));

        assert_eq!(fava.inner.relays.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn shutdown_closes_retained_scoped_work_without_erasing_it() {
        let fava = Fava::new(MemoryStore::default(), None, Arc::new(UnavailableTransport)).unwrap();
        let signer = Arc::new(LocalSigner::new(Keys::generate()));
        let public_key = signer.public_key();
        fava.accounts().add_signer(signer).unwrap();
        fava.accounts().select_account(public_key).unwrap();
        let scoped = fava.default();
        let subscription = scoped.subscribe(Filter::new().kind(Kind::TextNote));
        let records = subscription.records();

        let shutdown = fava.shutdown();
        assert!(matches!(
            scoped.sign(EventBuilder::new(Kind::TextNote, "after shutdown")),
            Err(fava_accounts::SignError::Closed)
        ));
        shutdown.await;
        fava.shutdown().await;
        assert!(records.changes().changed().await.is_err());
    }

    #[tokio::test]
    async fn abandoned_shutdown_still_joins_transport_and_record_receiver() {
        let (connects, mut requested) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryStore::default(),
            None,
            Arc::new(ControlledTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let subscription = fava
            .scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([relay]))),
                    ..Default::default()
                },
                ..Default::default()
            })
            .subscribe(Filter::new().kind(Kind::TextNote));
        let records = subscription.records();
        let session = requested.recv().await.unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (_incoming, received) = mpsc::channel(1);
        let (completion_started, started) = oneshot::channel();
        let (complete, completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = completion_started.send(());
                        let _ = completion.await;
                    }),
                })
                .is_ok()
        );
        assert!(matches!(
            written.recv().await,
            Some(OutboundFrame::Req { .. })
        ));

        let initiating = fava.shutdown();
        let shutdown = fava.shutdown();
        tokio::pin!(shutdown);
        drop(initiating);
        started.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(20), &mut shutdown)
                .await
                .is_err()
        );
        complete.send(()).unwrap();
        shutdown.await;

        assert!(fava.inner.record_thread.lock().unwrap().is_none());
        assert!(records.changes().changed().await.is_err());
    }
}
