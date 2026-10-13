use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava::{Fava, Scope, Sources, Update};
use fava_accounts::Signer;
use fava_event_model::{Event, EventRecord};
use fava_publications::{PublicationRecord, PublicationStore, RelayAnswer, StoreFailure};
use fava_relay::{
    BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
    TransportWriter,
};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Filter, Keys, Kind, RelayUrl};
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
    let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
    let fava = Fava::new(store.clone(), Arc::new(TestTransport { connects })).unwrap();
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
    let subscription = fava.default().subscribe(filter.clone());
    let records = subscription.records();
    let mut changes = records.changes();
    let signed = fava
        .default()
        .sign(EventBuilder::new(Kind::TextNote, "assembled"))
        .unwrap();
    let event: Event = signed.clone().into();
    let id = fava
        .scoped(Scope::default())
        .publish(EventRecord::new(Arc::new(event), BTreeMap::new()))
        .unwrap();

    let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
        .await
        .unwrap()
        .unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (_subscription_incoming, received) = mpsc::channel(1);
    assert!(
        session
            .send(TransportSession {
                writer: Arc::new(TestWriter(written)),
                incoming: received,
            })
            .is_ok()
    );
    assert!(matches!(
        tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap(),
        OutboundFrame::Req { .. }
    ));

    let publication_session =
        tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
    let (publication_written, mut publication_outbound) = mpsc::unbounded_channel();
    let (publication_incoming, publication_received) = mpsc::channel(1);
    assert!(
        publication_session
            .send(TransportSession {
                writer: Arc::new(TestWriter(publication_written)),
                incoming: publication_received,
            })
            .is_ok()
    );
    let sent = tokio::time::timeout(Duration::from_secs(1), publication_outbound.recv())
        .await
        .unwrap()
        .unwrap();
    let OutboundFrame::Event(sent) = sent else {
        panic!("publication relay wrote a non-event frame");
    };
    assert_eq!(sent, signed);
    publication_incoming
        .send(Ok(InboundFrame::Ok {
            event_id: signed.id,
            accepted: true,
            message: Some("accepted".into()),
        }))
        .await
        .unwrap();

    tokio::time::timeout(Duration::from_secs(1), changes.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(records.snapshot().as_ref()[0].id(), signed.id);
    assert_eq!(
        fava.default().query(&[filter]),
        records.snapshot().as_ref().to_vec()
    );

    tokio::time::timeout(Duration::from_secs(1), async {
        loop {
            let saved = store.load().unwrap();
            if saved.iter().any(|publication| {
                publication.id == id
                    && matches!(
                        publication.answers.get(&relay),
                        Some(RelayAnswer::Accepted { .. })
                    )
            }) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    drop(subscription);
    drop(fava);
    let reopened = Fava::new(
        store.clone(),
        Arc::new(TestTransport {
            connects: mpsc::unbounded_channel().0,
        }),
    )
    .unwrap();
    drop(reopened);
    let saved = store.load().unwrap();
    assert!(saved.iter().any(|publication| {
        publication.id == id
            && matches!(
                publication.answers.get(&relay),
                Some(RelayAnswer::Accepted { .. })
            )
    }));
}
