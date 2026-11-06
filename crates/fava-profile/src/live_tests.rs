use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use fava::{Fava, PreparedRouter, Signer};
use fava_primitives::{KIND_METADATA, RelayUrl, Timestamp};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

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

fn fava(relay: &RelayUrl) -> (Fava, MockTransport) {
    let transport = MockTransport::new();
    let relay = relay.clone();
    let fava = Fava::new(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
        [PreparedRouter::new(move |_| FixedRelay(relay.clone()))],
    )
    .unwrap();
    (fava, transport)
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
    let (fava, transport) = fava(&relay);
    let alice = TestAccount::new("alice");

    let live = fava.profile(alice.public_key());
    assert!(live.snapshot().is_none());

    tokio::time::timeout(Duration::from_secs(3), async {
        while transport.reqs().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the profile requests its kind 0");
    let (_, subscription_id, filters) = transport.reqs().remove(0);
    assert_eq!(filters.len(), 1);
    assert_eq!(filters[0].kinds, Some(BTreeSet::from([KIND_METADATA])));
    assert_eq!(
        filters[0].authors,
        Some(BTreeSet::from([alice.public_key()]))
    );

    for (name, at) in [("first", 1), ("second", 2)] {
        transport
            .relay(&relay)
            .push(named(&alice, name, at).await)
            .await;
        name_is(&live, name).await;
    }

    drop(live);
    tokio::time::timeout(Duration::from_secs(3), async {
        while !transport.closed(&subscription_id) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("dropping the profile closes its request");
}

/// A kind 0 already known shows, and another author's does not.
#[tokio::test]
async fn a_known_kind_0_shows_for_its_author_only() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, _transport) = fava(&relay);
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");
    fava.log_in(alice.signer());
    fava.publish(Profile::new().set_name("Alice"))
        .start()
        .unwrap();

    let known = fava.profile(alice.public_key());
    let other = fava.profile(bob.public_key());
    name_is(&known, "Alice").await;
    assert!(other.snapshot().is_none());
}
