use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use fava::{Fava, PreparedRouter, Signer};
use fava_primitives::{KIND_METADATA, RelayUrl, Timestamp};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay::{
    BoxFuture, ClientMessage, RelayMessage, Transport, TransportConnection, TransportError,
    TransportSession,
};
use fava_test_support::TestAccount;
use tokio::sync::{mpsc, oneshot};

use super::*;

struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

struct TestTransport(mpsc::UnboundedSender<oneshot::Sender<TransportSession>>);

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

    fn document(
        &self,
        _: RelayUrl,
    ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
        Box::pin(async { Err(TransportError::new("no test document")) })
    }
}

struct TestWriter(mpsc::UnboundedSender<ClientMessage>);

impl TransportConnection for TestWriter {
    fn close(&self) {}
    fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
        let sent = self.0.send(message);
        Box::pin(async move { sent.map_err(|_| TransportError::new("test connection closed")) })
    }
}

/// Routes every request to one relay.
struct FixedRelay(RelayUrl);

impl fava_routing::Router for FixedRelay {
    fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        let filters = request
            .as_read()
            .map(|read| read.filters().to_vec())
            .unwrap_or_default();
        Box::new(FixedRelayWork(self.0.clone(), filters))
    }
}

struct FixedRelayWork(RelayUrl, Vec<fava_primitives::FilterSnapshot>);

impl fava_routing::RouterWork for FixedRelayWork {
    fn routes(&self, _: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        fava_routing::RouterObservation {
            destinations: vec![fava_routing::Destination {
                relay: self.0.clone(),
                filters: self.1.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

type Connections = mpsc::UnboundedReceiver<oneshot::Sender<TransportSession>>;

fn fava(relay: &RelayUrl) -> (Fava, Connections) {
    let (connects, awaiting) = mpsc::unbounded_channel();
    let relay = relay.clone();
    let fava = Fava::new(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(TestTransport(connects))),
        [PreparedRouter::new(move |_| FixedRelay(relay.clone()))],
    )
    .unwrap();
    (fava, awaiting)
}

async fn named(account: &TestAccount, name: &str, at: u64) -> Event {
    account
        .signer()
        .sign(
            Profile::new()
                .set_name(name)
                .created_at(Timestamp::from_secs(at)),
        )
        .await
        .unwrap()
}

async fn name_is(live: &Live<Option<Profile>>, expected: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let name = live.snapshot().as_ref().as_ref().and_then(Profile::name);
            if name.as_deref() == Some(expected) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the profile reaches the expected name");
}

/// Asking for a profile requests the key's kind 0 on the routed relay, the relay's answer shows, a
/// newer kind 0 replaces it, and dropping the value closes the request.
#[tokio::test]
async fn a_profile_requests_the_kind_0_follows_its_replacements_and_closes_when_dropped() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, mut connects) = fava(&relay);
    let alice = TestAccount::new("alice");

    let live = profile(&fava, alice.public_key());
    assert!(live.snapshot().is_none());

    let session = connects.recv().await.unwrap();
    let (written, mut outbound) = mpsc::unbounded_channel();
    let (incoming, received) = mpsc::channel(8);
    assert!(
        session
            .send(TransportSession {
                connection: Arc::new(TestWriter(written)),
                incoming: received,
            })
            .is_ok()
    );
    let ClientMessage::Req {
        subscription_id,
        filters,
    } = outbound.recv().await.unwrap()
    else {
        panic!("expected REQ");
    };
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].kinds, Some(BTreeSet::from([KIND_METADATA])));
    assert_eq!(
        filters[0].authors,
        Some(BTreeSet::from([alice.public_key()]))
    );

    for (name, at) in [("first", 1), ("second", 2)] {
        incoming
            .send(Ok(RelayMessage::Event {
                subscription_id: subscription_id.clone(),
                event: named(&alice, name, at).await,
            }))
            .await
            .unwrap();
        name_is(&live, name).await;
    }

    drop(live);
    loop {
        let message = tokio::time::timeout(Duration::from_secs(3), outbound.recv())
            .await
            .expect("dropping the profile closes its request")
            .unwrap();
        if matches!(message, ClientMessage::Close { subscription_id: ref closed } if *closed == subscription_id)
        {
            break;
        }
    }
}

/// A kind 0 already known shows, and another author's does not.
#[tokio::test]
async fn a_known_kind_0_shows_for_its_author_only() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, _connects) = fava(&relay);
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    fava.log_in(alice.signer());
    fava.publish(Profile::new().set_name("Alice"))
        .start()
        .unwrap();

    let known = profile(&fava, alice.public_key());
    let other = profile(&fava, bob.public_key());
    name_is(&known, "Alice").await;
    assert!(other.snapshot().is_none());
}
