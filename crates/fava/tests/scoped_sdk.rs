use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Scope, Sources, Update};
use fava_accounts::Signer;
use fava_event_model::{Event, EventRecord, Names, Supporting, matches_filter};
use fava_event_store::{EventStore, StoreBackend};
use fava_publications::{PublicationRecord, PublicationStore, RelayAnswer, StoreFailure};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, RelayUrl};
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

#[derive(Clone, Default)]
struct MemoryCache(Arc<Mutex<BTreeMap<EventId, EventRecord>>>);

impl StoreBackend for MemoryCache {
    type Error = std::convert::Infallible;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
        let mut held = self.0.lock().unwrap();
        for record in records {
            held.insert(record.id(), record.clone());
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .values()
            .filter(|record| {
                filters
                    .iter()
                    .any(|filter| matches_filter(record.event(), filter))
            })
            .cloned()
            .collect())
    }

    fn read_named(&self, _: &Names) -> Result<Supporting, Self::Error> {
        Ok(Supporting::default())
    }

    fn count(&self) -> Result<u64, Self::Error> {
        Ok(self.0.lock().unwrap().len() as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        Ok(self.0.lock().unwrap().contains_key(id))
    }

    fn remove(&self, ids: &std::collections::BTreeSet<EventId>) -> Result<(), Self::Error> {
        let mut held = self.0.lock().unwrap();
        for id in ids {
            held.remove(id);
        }
        Ok(())
    }
}

#[derive(Clone)]
struct TestTransport {
    connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
}

impl Transport for TestTransport {
    fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
        let connects = self.connects.clone();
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

    fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("test transport has no document")) })
    }
}

struct TestWriter(mpsc::UnboundedSender<OutboundFrame>);

impl TransportWriter for TestWriter {
    fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(frame);
        Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
    }
}

#[tokio::test]
async fn scoped_and_default_sdk_path_signs_publishes_observes_and_reopens() {
    let store = MemoryStore::default();
    let cache_backend = MemoryCache::default();
    let cache = EventStore::new(cache_backend.clone());
    let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
    let fava = Fava::new(
        store.clone(),
        Some(Arc::new(cache.clone())),
        Arc::new(TestTransport { connects }),
    )
    .unwrap();
    let signer = Arc::new(LocalSigner::new(Keys::generate()));
    let account = signer.public_key();
    let relay = RelayUrl::parse("wss://relay.example").unwrap();

    fava.accounts().add_signer(signer).unwrap();
    fava.apply(Scope {
        account: Update::set(Some(account)),
        sources: Sources {
            exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
            ..Default::default()
        },
    });

    let filter = Filter::new().kind(Kind::TextNote).author(account);
    let cache_filter = Filter::new().kind(Kind::Metadata);
    let cached: Event = EventBuilder::new(Kind::Metadata, "cached")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    let cached = EventRecord::new(Arc::new(cached), BTreeMap::new());
    cache_backend.write(std::slice::from_ref(&cached)).unwrap();
    let subscription = fava.default().subscribe(filter.clone());
    let records = subscription.records();
    let mut changes = records.changes();
    let signed = fava
        .default()
        .sign(EventBuilder::new(Kind::TextNote, "assembled"))
        .unwrap();
    let event: Event = signed.clone().into();
    let id = fava
        .scoped(Scope {
            sources: Sources {
                cache: Some(false),
                ..Default::default()
            },
            ..Default::default()
        })
        .publish(EventRecord::new(Arc::new(event), BTreeMap::new()))
        .unwrap();

    let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(1);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received,
                completion: Box::pin(async {}),
            })
            .is_ok()
    );
    let mut requested = false;
    let mut sent = None;
    while !requested || sent.is_none() {
        match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req { .. } => requested = true,
            OutboundFrame::Event(event) => sent = Some(event),
            frame => panic!("scoped relay wrote {frame:?}"),
        }
    }
    let sent = sent.unwrap();
    assert_eq!(sent, signed);
    incoming
        .send(Ok(InboundFrame::Ok {
            event_id: signed.id,
            accepted: true,
            message: Some("accepted".into()),
        }))
        .await
        .unwrap();

    let accepted = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let publication = fava.default().publication(id).unwrap();
            if matches!(
                publication.answers.get(&relay),
                Some(RelayAnswer::Accepted { .. })
            ) {
                return publication;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(matches!(
        accepted.record.relays().get(&relay),
        Some(Some(_))
    ));
    tokio::time::timeout(Duration::from_secs(1), async {
        while !cache_backend.contains(&signed.id).unwrap() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    let visible = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let records = fava.default().query(&[filter.clone()]);
            if matches!(
                records.as_slice(),
                [record] if matches!(record.relays().get(&relay), Some(Some(_)))
            ) {
                return records;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    changes.changed().await.unwrap();
    assert_eq!(records.snapshot().as_ref().to_vec(), visible);

    drop(subscription);
    drop(fava);
    let reopened = Fava::new(
        store.clone(),
        Some(Arc::new(cache)),
        Arc::new(TestTransport {
            connects: mpsc::unbounded_channel().0,
        }),
    )
    .unwrap();
    let reopened_publication = reopened.default().publication(id).unwrap();
    assert_eq!(reopened_publication, accepted);
    let reopened_records = tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let records = reopened.default().query(&[filter.clone()]);
            if !records.is_empty() {
                return records;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(reopened_records, visible);
    assert_eq!(
        reopened.default().query(&[cache_filter.clone()]),
        vec![cached]
    );
    assert!(
        reopened
            .scoped(Scope {
                sources: Sources {
                    cache: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            })
            .query(&[cache_filter])
            .is_empty()
    );
}
