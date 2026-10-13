//! Durable publication intents and their retained event records.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use fava_accounts::Accounts;
use fava_event_model::{Event, EventRecord, Names, Source, Supporting, matches_filter, supersedes};
use fava_relay::{Relay, Sent};
use fava_routing::{RouteRequest, Routing};
use fava_scope::ResolvedScope;
use nostr::prelude::{Filter, Kind, RelayUrl, Timestamp};
use serde::{Deserialize, Serialize};

/// Stable identity allocated for one publication intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PublicationId(u128);

impl PublicationId {
    pub fn new() -> Self {
        static SEQUENCE: AtomicU64 = AtomicU64::new(0);
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before unix epoch")
                .as_nanos()
                << 32
                | u128::from(SEQUENCE.fetch_add(1, Ordering::Relaxed) as u32),
        )
    }
}

impl fmt::Display for PublicationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:032x}", self.0)
    }
}

/// A relay's first answer for one publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RelayAnswer {
    Accepted { message: String, at: Timestamp },
    Refused { message: String },
}

/// All durable facts of one independently resumable publication intent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicationRecord {
    pub id: PublicationId,
    pub record: EventRecord,
    pub scope: ResolvedScope,
    pub targets: BTreeSet<RelayUrl>,
    pub answers: BTreeMap<RelayUrl, RelayAnswer>,
    pub stopped: bool,
}

impl PublicationRecord {
    pub fn unanswered_relays(&self) -> impl Iterator<Item = &RelayUrl> {
        self.targets
            .iter()
            .filter(|relay| !self.answers.contains_key(*relay))
    }
}

/// Physical persistence failure from the selected publication store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFailure(String);

impl StoreFailure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for StoreFailure {}

/// Per-intent persistence. The adapter owns its format and retention.
pub trait PublicationStore: Send + Sync + 'static {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure>;
    fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure>;
}

/// The assembled producers that advance saved publication intents.
#[derive(Clone)]
struct Delivery {
    accounts: Accounts,
    routing: Routing,
    relay: Arc<dyn Fn(RelayUrl) -> Relay + Send + Sync>,
}

impl Delivery {
    fn new(
        accounts: Accounts,
        routing: Routing,
        relay: impl Fn(RelayUrl) -> Relay + Send + Sync + 'static,
    ) -> Self {
        Self {
            accounts,
            routing,
            relay: Arc::new(relay),
        }
    }
}

/// A publication could not be admitted.
#[derive(Debug)]
pub enum PublishError {
    NoDeliveryPath,
    Store(StoreFailure),
}

impl fmt::Display for PublishError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDeliveryPath => formatter.write_str("publication has no delivery path"),
            Self::Store(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for PublishError {}

/// Owns independent durable publication intents and supplies their retained records.
#[derive(Clone)]
pub struct Publications {
    store: Arc<dyn PublicationStore>,
    records: Arc<Mutex<BTreeMap<PublicationId, PublicationRecord>>>,
    delivery: Option<Delivery>,
    running: Arc<Mutex<BTreeSet<PublicationId>>>,
}

impl Publications {
    pub fn open(store: impl PublicationStore) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records = store
            .load()?
            .into_iter()
            .map(|record| (record.id, record))
            .collect();
        Ok(Self {
            store,
            records: Arc::new(Mutex::new(records)),
            delivery: None,
            running: Arc::new(Mutex::new(BTreeSet::new())),
        })
    }

    /// Opens stored intents and resumes their signing, routing, and sends.
    pub fn open_with_delivery(
        store: impl PublicationStore,
        accounts: Accounts,
        routing: Routing,
        relay: impl Fn(RelayUrl) -> Relay + Send + Sync + 'static,
    ) -> Result<Self, StoreFailure> {
        let store = Arc::new(store);
        let records: BTreeMap<_, _> = store
            .load()?
            .into_iter()
            .map(|record| (record.id, record))
            .collect();
        let publications = Self {
            store,
            records: Arc::new(Mutex::new(records)),
            delivery: Some(Delivery::new(accounts, routing, relay)),
            running: Arc::new(Mutex::new(BTreeSet::new())),
        };
        let ids = publications
            .records
            .lock()
            .expect("publication records lock poisoned")
            .keys()
            .copied()
            .collect::<Vec<_>>();
        for id in ids {
            publications.resume(id);
        }
        Ok(publications)
    }

    /// Retains one full record and the resolved scope that directed it.
    pub fn publish(
        &self,
        record: EventRecord,
        scope: ResolvedScope,
    ) -> Result<PublicationId, PublishError> {
        if !scope.relays() || (scope.work_relays().is_empty() && !scope.uses_routers()) {
            return Err(PublishError::NoDeliveryPath);
        }
        let mut relays = record.relays().clone();
        let targets = scope.work_relays().clone();
        for relay in &targets {
            relays.entry(relay.clone()).or_insert(None);
        }
        let publication = PublicationRecord {
            id: PublicationId::new(),
            record: EventRecord::new(Arc::clone(record.event()), relays),
            scope,
            targets,
            answers: BTreeMap::new(),
            stopped: false,
        };
        self.store.save(&publication).map_err(PublishError::Store)?;
        let id = publication.id;
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .insert(id, publication);
        self.resume(id);
        Ok(id)
    }

    pub fn publication(&self, id: PublicationId) -> Option<PublicationRecord> {
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .get(&id)
            .cloned()
    }

    pub fn answer(
        &self,
        id: PublicationId,
        relay: RelayUrl,
        answer: RelayAnswer,
    ) -> Result<(), StoreFailure> {
        self.change(id, |publication| {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                publication.answers.entry(relay.clone())
            {
                if let RelayAnswer::Accepted { at, .. } = &answer {
                    let mut relays = publication.record.relays().clone();
                    relays.insert(relay.clone(), Some(*at));
                    publication.record =
                        EventRecord::new(Arc::clone(publication.record.event()), relays);
                }
                entry.insert(answer);
            }
        })
    }

    pub fn stop(&self, id: PublicationId) -> Result<(), StoreFailure> {
        self.change(id, |publication| publication.stopped = true)
    }

    fn change(
        &self,
        id: PublicationId,
        change: impl FnOnce(&mut PublicationRecord),
    ) -> Result<(), StoreFailure> {
        let mut records = self
            .records
            .lock()
            .expect("publication records lock poisoned");
        let Some(publication) = records.get(&id).cloned() else {
            return Ok(());
        };
        let mut publication = publication;
        change(&mut publication);
        self.store.save(&publication)?;
        records.insert(id, publication);
        Ok(())
    }

    fn resume(&self, id: PublicationId) {
        let Some(delivery) = self.delivery.clone() else {
            return;
        };
        if !self
            .running
            .lock()
            .expect("publication runners lock poisoned")
            .insert(id)
        {
            return;
        }
        let publications = self.clone();
        tokio::spawn(async move {
            publications.deliver(id, delivery).await;
            publications
                .running
                .lock()
                .expect("publication runners lock poisoned")
                .remove(&id);
        });
    }

    async fn deliver(&self, id: PublicationId, delivery: Delivery) {
        let Some(record) = self.publication(id) else {
            return;
        };
        if record.stopped {
            return;
        }
        let Some(event) = self.signed_event(id, &delivery, &record).await else {
            return;
        };
        let route = record.scope.uses_routers().then(|| {
            delivery
                .routing
                .route(RouteRequest::publication(event.clone()))
        });
        loop {
            if let Some(route) = &route {
                let snapshot = route.snapshot();
                let destinations = snapshot
                    .destinations()
                    .iter()
                    .map(|destination| destination.relay().clone());
                if self.add_targets(id, destinations).is_err() {
                    return;
                }
            }
            if self
                .send_pending(id, &delivery, event.clone())
                .await
                .is_err()
            {
                return;
            }
            let Some(route) = &route else {
                return;
            };
            if route.snapshot().finished() || route.live().changed().await.is_err() {
                return;
            }
        }
    }

    async fn signed_event(
        &self,
        id: PublicationId,
        delivery: &Delivery,
        record: &PublicationRecord,
    ) -> Option<nostr::prelude::Event> {
        if let Some(event) = record.record.event().signed() {
            return Some(event);
        }
        let body = record.record.event();
        let builder = nostr::prelude::EventBuilder::new(body.kind, body.content.clone())
            .tags(body.tags.clone())
            .custom_created_at(body.created_at);
        let author = record.scope.account().unwrap_or(body.pubkey);
        let mut signing = delivery.accounts.wait_and_sign(builder, author).live();
        loop {
            if let Some(result) = signing.snapshot().as_ref() {
                let signed = result.as_ref().ok()?.clone();
                let event: Event = signed.clone().into();
                self.change(id, |publication| {
                    publication.record =
                        EventRecord::new(Arc::new(event), publication.record.relays().clone());
                })
                .ok()?;
                return Some(signed);
            }
            signing.changed().await.ok()?;
        }
    }

    fn add_targets(
        &self,
        id: PublicationId,
        targets: impl IntoIterator<Item = RelayUrl>,
    ) -> Result<(), StoreFailure> {
        self.change(id, |publication| {
            let mut relays = publication.record.relays().clone();
            for relay in targets {
                publication.targets.insert(relay.clone());
                relays.entry(relay).or_insert(None);
            }
            publication.record = EventRecord::new(Arc::clone(publication.record.event()), relays);
        })
    }

    async fn send_pending(
        &self,
        id: PublicationId,
        delivery: &Delivery,
        event: nostr::prelude::Event,
    ) -> Result<(), StoreFailure> {
        let Some(record) = self.publication(id) else {
            return Ok(());
        };
        let mut sends = tokio::task::JoinSet::new();
        for relay in record.unanswered_relays().cloned() {
            let send = (delivery.relay)(relay.clone()).send(event.clone());
            sends.spawn(async move { (relay, send.await) });
        }
        while let Some(Ok((relay, sent))) = sends.join_next().await {
            let answer = match sent {
                Sent::Accepted { message } => RelayAnswer::Accepted {
                    message,
                    at: Timestamp::now(),
                },
                Sent::Refused { message } => RelayAnswer::Refused { message },
            };
            self.answer(id, relay, answer)?;
        }
        Ok(())
    }
}

impl Source for Publications {
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.records
            .lock()
            .expect("publication records lock poisoned")
            .values()
            .filter(|publication| {
                filters
                    .iter()
                    .any(|filter| matches_filter(publication.record.event(), filter))
            })
            .map(|publication| publication.record.clone())
            .collect()
    }

    fn support(&self, names: &Names) -> Supporting {
        let mut support = Supporting::default();
        for publication in self
            .records
            .lock()
            .expect("publication records lock poisoned")
            .values()
        {
            if names.ids.contains(&publication.record.id()) {
                support.events.insert(
                    publication.record.id(),
                    Arc::clone(publication.record.event()),
                );
                support
                    .relays
                    .insert(publication.record.id(), publication.record.relays().clone());
            }
            let event = publication.record.event();
            if event.kind == Kind::EventDeletion {
                support.deletions.push(Arc::clone(event));
            }
            if let Some(coordinate) = event
                .coordinate()
                .filter(|coordinate| names.addresses.contains(coordinate))
            {
                support
                    .newest
                    .entry(coordinate)
                    .and_modify(|held| {
                        if supersedes(event, held) {
                            *held = Arc::clone(event);
                        }
                    })
                    .or_insert_with(|| Arc::clone(event));
            }
        }
        support
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_scope::{Scope, Sources, Update};
    use fava_signer_local::LocalSigner;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};
    use std::collections::BTreeSet;
    use tokio::sync::{mpsc, oneshot};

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

    #[derive(Clone)]
    struct TestTransport(mpsc::UnboundedSender<oneshot::Sender<TransportSession>>);

    struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for TestWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
        }
    }

    impl Transport for TestTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.0.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("test connection refused"))
            })
        }
    }

    #[test]
    fn retains_a_full_record_scope_and_intended_relay() {
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "hello")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let publications = Publications::open(MemoryStore::default()).unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([relay.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });

        let id = publications
            .publish(
                EventRecord::new(Arc::new(event), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();

        let publication = publications.publication(id).unwrap();
        assert_eq!(publication.scope, scope);
        assert_eq!(publication.record.relays().get(&relay), Some(&None));
        assert_eq!(
            publications.select(&[Filter::new()]),
            vec![publication.record]
        );
    }

    #[test]
    fn support_and_answers_keep_facts_separate_from_delivery_targets() {
        let keys = Keys::generate();
        let observed = RelayUrl::parse("wss://observed.example").unwrap();
        let target = RelayUrl::parse("wss://target.example").unwrap();
        let scope = ResolvedScope::from(Scope {
            sources: Sources {
                on_relays: Some(BTreeSet::from([target.clone()])),
                ..Default::default()
            },
            ..Default::default()
        });
        fn make(
            keys: &Keys,
            kind: Kind,
            created_at: u64,
            tags: impl IntoIterator<Item = Tag>,
        ) -> Event {
            EventBuilder::new(kind, "")
                .tags(tags)
                .custom_created_at(Timestamp::from_secs(created_at))
                .finalize(keys)
                .unwrap()
                .into()
        }
        let old = make(&keys, Kind::Metadata, 1, []);
        let new = make(&keys, Kind::Metadata, 2, []);
        let note = make(&keys, Kind::TextNote, 3, []);
        let deletion = make(&keys, Kind::EventDeletion, 4, [Tag::event(note.id)]);
        let publications = Publications::open(MemoryStore::default()).unwrap();
        let old_id = publications
            .publish(
                EventRecord::new(Arc::new(old.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(new.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(note.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();
        publications
            .publish(
                EventRecord::new(Arc::new(deletion.clone()), BTreeMap::new()),
                scope.clone(),
            )
            .unwrap();

        let support = publications.support(&Names {
            ids: BTreeSet::from([note.id]),
            addresses: BTreeSet::from([old.coordinate().unwrap()]),
        });
        assert_eq!(support.events.get(&note.id), Some(&Arc::new(note)));
        assert_eq!(
            support.newest.get(&old.coordinate().unwrap()),
            Some(&Arc::new(new))
        );
        assert_eq!(support.deletions, vec![Arc::new(deletion)]);

        let incoming: Event = EventBuilder::new(Kind::TextNote, "incoming")
            .finalize(&keys)
            .unwrap()
            .into();
        let incoming_id = publications
            .publish(
                EventRecord::new(
                    Arc::new(incoming),
                    BTreeMap::from([(observed.clone(), Some(Timestamp::from_secs(5)))]),
                ),
                scope,
            )
            .unwrap();
        assert_eq!(
            publications
                .publication(incoming_id)
                .unwrap()
                .unanswered_relays()
                .cloned()
                .collect::<Vec<_>>(),
            vec![target.clone()]
        );

        let accepted_at = Timestamp::from_secs(6);
        publications
            .answer(
                old_id,
                target.clone(),
                RelayAnswer::Accepted {
                    message: "stored".into(),
                    at: accepted_at,
                },
            )
            .unwrap();
        let accepted = publications.publication(old_id).unwrap();
        assert_eq!(
            accepted.record.relays().get(&target),
            Some(&Some(accepted_at))
        );
        assert_eq!(
            accepted.answers.get(&target),
            Some(&RelayAnswer::Accepted {
                message: "stored".into(),
                at: accepted_at,
            })
        );
    }

    #[tokio::test]
    async fn reopens_signs_and_sends_a_saved_intent() {
        let keys = Keys::generate();
        let signed = EventBuilder::new(Kind::TextNote, "saved")
            .finalize(&keys)
            .unwrap();
        let unsigned = Event {
            sig: None,
            ..signed.clone().into()
        };
        let relay_url = RelayUrl::parse("wss://relay.example").unwrap();
        let scope = ResolvedScope::from(Scope {
            account: Update::set(Some(keys.public_key())),
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([relay_url.clone()]))),
                ..Default::default()
            },
        });
        let store = MemoryStore::default();
        let saved = Publications::open(store.clone()).unwrap();
        let id = saved
            .publish(EventRecord::new(Arc::new(unsigned), BTreeMap::new()), scope)
            .unwrap();
        drop(saved);

        let accounts = Accounts::new();
        accounts
            .add_signer(Arc::new(LocalSigner::new(keys)))
            .unwrap();
        let (connects, mut requested) = mpsc::unbounded_channel();
        let transport = Arc::new(TestTransport(connects));
        let (records, _) = mpsc::unbounded_channel();
        let relay = Relay::new(relay_url.clone(), transport, records);
        let publications =
            Publications::open_with_delivery(store, accounts, Routing::new(), move |_| {
                relay.clone()
            })
            .unwrap();

        let request = tokio::time::timeout(std::time::Duration::from_secs(1), requested.recv())
            .await
            .unwrap()
            .unwrap();
        let (writes, mut written) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(2);
        assert!(
            request
                .send(TransportSession {
                    writer: Arc::new(TestWriter(writes)),
                    incoming: received,
                })
                .is_ok()
        );
        let event = match written.recv().await.unwrap() {
            OutboundFrame::Event(event) => event,
            _ => panic!("publication wrote a non-event"),
        };
        assert_eq!(event.id, signed.id);
        incoming
            .send(Ok(InboundFrame::Ok {
                event_id: event.id,
                accepted: true,
                message: Some("stored".into()),
            }))
            .await
            .unwrap();
        let publication = tokio::time::timeout(std::time::Duration::from_secs(1), async {
            loop {
                let publication = publications.publication(id).unwrap();
                if publication.answers.contains_key(&relay_url) {
                    return publication;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(publication.record.event().sig.is_some());
        assert!(matches!(
            publication.answers.get(&relay_url),
            Some(RelayAnswer::Accepted { message, .. }) if message == "stored"
        ));
    }
}
