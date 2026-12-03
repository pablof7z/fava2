use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use fava::{Fava, PreparedRouter, Signer};
use fava_live::Live;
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
    let fava = Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([PreparedRouter::new(move |_| FixedRelay(relay.clone()))])
    .build()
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

    let query = fava.profile(alice.public_key());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(transport.reqs().is_empty());

    let live = query.start().live();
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

    let known = fava.profile(alice.public_key()).start().live();
    let other = fava.profile(bob.public_key()).start().live();
    name_is(&known, "Alice").await;
    assert!(other.snapshot().is_none());
}

struct DiscoveringRelay(FixedRelay, Live<bool>);
struct DiscoveringWork(Box<dyn fava_routing::RouterWork>, Live<bool>);

impl fava_routing::Router for DiscoveringRelay {
    fn open(&self, request: &fava_routing::RouteRequest) -> Box<dyn fava_routing::RouterWork> {
        Box::new(DiscoveringWork(self.0.open(request), self.1.clone()))
    }
}

impl fava_routing::RouterWork for DiscoveringWork {
    fn routes(&self, earlier: &[fava_routing::Destination]) -> fava_routing::RouterObservation {
        let mut route = self.0.routes(earlier);
        route.finished = *self.1.snapshot();
        route
    }

    fn changes(&self) -> Option<fava_live::Changes> {
        Some(self.1.changes())
    }
}

#[tokio::test]
async fn empty_profile_waits_for_route_completion_after_eose() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let discovery = fava_live::Value::new(false);
    let transport = MockTransport::new();
    let fava = Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers([PreparedRouter::new({
        let route = discovery.live();
        move |_| DiscoveringRelay(FixedRelay(relay.clone()), route.clone())
    })])
    .build()
    .unwrap();
    let alice = TestAccount::new("alice");
    let key = alice.public_key();
    let edit = tokio::spawn(async move { profile_for_edit(&fava, key).await });

    // The finite read released the first REQ after EOSE, but a router can still add a relay.
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Some((_, id, _)) = transport.reqs().first()
                && transport.closed(id)
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!edit.is_finished());
    discovery.set(true).unwrap();
    let blank = tokio::time::timeout(Duration::from_secs(3), edit)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(blank.name().is_none());
    assert!(serde_json::to_value(blank.event_builder()).unwrap()["pubkey"].is_null());
}

#[tokio::test]
async fn a_profile_read_uses_the_event_before_eose_and_reports_refusal() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = fava(&relay);
    let alice = TestAccount::new("alice");
    transport
        .relay(&relay)
        .store([named(&alice, "Alice", 1).await]);
    let selected = tokio::time::timeout(
        Duration::from_secs(3),
        profile_for_edit(&fava, alice.public_key()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(selected.name().as_deref(), Some("Alice"));
    assert!(serde_json::to_value(selected.event_builder()).unwrap()["pubkey"].is_null());

    transport.relay(&relay).refuse(true);
    let known = tokio::time::timeout(
        Duration::from_secs(3),
        profile_for_edit(&fava, alice.public_key()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(known.name().as_deref(), Some("Alice"));
    let bob = TestAccount::new("bob");
    let failed = tokio::time::timeout(
        Duration::from_secs(3),
        profile_for_edit(&fava, bob.public_key()),
    )
    .await
    .unwrap();
    assert!(matches!(failed, Err(ProfileReadError::Relay { url, .. }) if url == relay));
}
