use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use fava::{By, Fava, PreparedRouter, Signer};
use fava_event_builder::EventBuilder;
use fava_live::Value;
use fava_primitives::{
    Coordinate, Event, KIND_EVENT_DELETION, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Timestamp,
};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_test_support::TestAccount;
use fava_transport_mock::MockTransport;

use super::*;

const HASH_V1: &str = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
const HASH_V2: &str = "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a";
const HASH_V3: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct NoStore;

impl PublicationStore for NoStore {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }

    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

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

fn fava_with_router(relay: Option<&RelayUrl>) -> (Fava, MockTransport) {
    let transport = MockTransport::new();
    let routers: Vec<PreparedRouter> = relay
        .map(|url| {
            let url = url.clone();
            vec![PreparedRouter::new(move |_| FixedRelay(url.clone()))]
        })
        .unwrap_or_default();
    let fava = Fava::builder(
        NoStore,
        Arc::new(fava_event_store::EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        )),
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .routers(routers)
    .build()
    .unwrap();
    (fava, transport)
}

async fn sign_manifest(
    account: &TestAccount,
    kind: u16,
    d: Option<&str>,
    hash: Option<&str>,
    title: &str,
    at: u64,
) -> Event {
    let mut builder = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(at))
        .set_content(format!("Description for {title}"))
        .tag(Tag::custom("title", [title]));
    if let Some(d) = d {
        builder = builder.tag(Tag::identifier(d));
    }
    if let Some(hash) = hash {
        builder = builder.tag(Tag::custom("x", [hash]));
    }
    account.signer().sign(builder).await.unwrap()
}

async fn wait_until(mut predicate: impl FnMut() -> bool, message: &str) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !predicate() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect(message);
}

#[tokio::test]
async fn snapshot_5129_resolves_with_additive_relay_hints_and_closes_on_drop() {
    let hint_relay = RelayUrl::parse("wss://hint.example").unwrap();
    let (fava, transport) = fava_with_router(None);
    let author = TestAccount::new("snap-author");
    let snap = sign_manifest(
        &author,
        KIND_NAPPLET_SNAPSHOT,
        None,
        Some(HASH_V1),
        "v1",
        10,
    )
    .await;
    transport.relay(&hint_relay).store([snap.clone()]);

    let reference = NappletRef::snapshot(snap.id);
    let sub = fava.napplet(&reference).on_relays([hint_relay]).start();
    let live = sub.live();

    wait_until(
        || {
            live.snapshot()
                .iter()
                .any(|m| m.id == snap.id && m.artifact_hash == HASH_V1)
        },
        "snapshot manifest resolves via hint relay",
    )
    .await;

    let reqs = transport.reqs();
    assert_eq!(reqs.len(), 1);
    let (_, subscription_id, filters) = &reqs[0];
    assert_eq!(
        filters[0].kinds,
        Some(BTreeSet::from([KIND_NAPPLET_SNAPSHOT]))
    );
    assert_eq!(filters[0].ids, Some(BTreeSet::from([snap.id])));
    let subscription_id = subscription_id.clone();

    drop(live);
    drop(sub);
    wait_until(
        || transport.closed(&subscription_id),
        "dropping live handle and subscription closes the relay request",
    )
    .await;
}

#[tokio::test]
async fn root_15129_tracks_newer_replacements_and_ignores_older_arrivals() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = fava_with_router(Some(&relay));
    let author = TestAccount::new("root-author");

    let reference = NappletRef::root(author.public_key());
    let sub = fava.napplet(&reference).start();
    let live = sub.live();
    wait_until(
        || !transport.reqs().is_empty(),
        "REQ opened for root manifest",
    )
    .await;

    let v2 = sign_manifest(&author, KIND_NAPPLET_ROOT, None, Some(HASH_V2), "v2", 20).await;
    transport.relay(&relay).push(v2.clone()).await;
    wait_until(
        || {
            live.snapshot().len() == 1
                && live.snapshot().iter().next().unwrap().artifact_hash == HASH_V2
        },
        "v2 root manifest arrives",
    )
    .await;

    // Out-of-order older v1 must not overwrite v2.
    let v1 = sign_manifest(&author, KIND_NAPPLET_ROOT, None, Some(HASH_V1), "v1", 10).await;
    transport.relay(&relay).push(v1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(live.snapshot().len(), 1);
    assert_eq!(
        live.snapshot().iter().next().unwrap().artifact_hash,
        HASH_V2
    );

    // Newer v3 replaces v2.
    let v3 = sign_manifest(&author, KIND_NAPPLET_ROOT, None, Some(HASH_V3), "v3", 30).await;
    transport.relay(&relay).push(v3).await;
    wait_until(
        || {
            live.snapshot().len() == 1
                && live.snapshot().iter().next().unwrap().artifact_hash == HASH_V3
        },
        "v3 root manifest replaces v2",
    )
    .await;
}

#[tokio::test]
async fn named_35129_isolates_identifiers_updates_and_retracts_on_deletion_or_invalid_replacement()
{
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = fava_with_router(Some(&relay));
    let author = TestAccount::new("named-author");

    let cal_ref = NappletRef::named(author.public_key(), "calendar").unwrap();
    let feed_ref = NappletRef::named(author.public_key(), "feed").unwrap();
    let cal_sub = fava.napplet(&cal_ref).start();
    let feed_sub = fava.napplet(&feed_ref).start();
    let cal_live = cal_sub.live();
    let feed_live = feed_sub.live();

    wait_until(|| !transport.reqs().is_empty(), "REQs opened").await;

    let cal_v1 = sign_manifest(
        &author,
        KIND_NAPPLET_NAMED,
        Some("calendar"),
        Some(HASH_V1),
        "Calendar v1",
        10,
    )
    .await;
    let feed_v1 = sign_manifest(
        &author,
        KIND_NAPPLET_NAMED,
        Some("feed"),
        Some(HASH_V2),
        "Feed v1",
        10,
    )
    .await;
    transport.relay(&relay).push(cal_v1.clone()).await;
    transport.relay(&relay).push(feed_v1.clone()).await;

    wait_until(
        || {
            cal_live.snapshot().len() == 1
                && cal_live.snapshot().iter().next().unwrap().title.as_deref()
                    == Some("Calendar v1")
        },
        "calendar resolves",
    )
    .await;
    wait_until(
        || {
            feed_live.snapshot().len() == 1
                && feed_live.snapshot().iter().next().unwrap().title.as_deref() == Some("Feed v1")
        },
        "feed resolves independently",
    )
    .await;

    // Newer valid replacement updates calendar without affecting feed.
    let cal_v2 = sign_manifest(
        &author,
        KIND_NAPPLET_NAMED,
        Some("calendar"),
        Some(HASH_V3),
        "Calendar v2",
        20,
    )
    .await;
    transport.relay(&relay).push(cal_v2.clone()).await;
    wait_until(
        || {
            cal_live.snapshot().len() == 1
                && cal_live.snapshot().iter().next().unwrap().artifact_hash == HASH_V3
                && cal_live.snapshot().iter().next().unwrap().title.as_deref()
                    == Some("Calendar v2")
        },
        "calendar updates to v2",
    )
    .await;
    assert_eq!(
        feed_live.snapshot().iter().next().unwrap().artifact_hash,
        HASH_V2
    );

    // Malformed replacement (missing `x` tag) supersedes cal_v2 -> retracts cleanly to empty.
    let cal_broken = sign_manifest(
        &author,
        KIND_NAPPLET_NAMED,
        Some("calendar"),
        None,
        "Broken Calendar",
        30,
    )
    .await;
    transport.relay(&relay).push(cal_broken).await;
    wait_until(
        || cal_live.snapshot().is_empty(),
        "malformed replacement retracts stale calendar manifest",
    )
    .await;

    // NIP-09 deletion of feed arrives via a kind-5 subscription and retracts feed cleanly to empty.
    let _deletions = fava
        .subscribe(
            fava::Filter::new()
                .kinds(KIND_EVENT_DELETION)
                .authors(author.public_key()),
        )
        .start();
    wait_until(
        || {
            transport.reqs().iter().any(|(_, _, filters)| {
                filters
                    .iter()
                    .any(|filter| filter.kinds == Some(BTreeSet::from([KIND_EVENT_DELETION])))
            })
        },
        "kind-5 deletion REQ opened",
    )
    .await;
    let feed_coord = Coordinate::new(KIND_NAPPLET_NAMED, author.public_key()).identifier("feed");
    let delete_feed = author
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_EVENT_DELETION)
                .created_at(Timestamp::from_secs(40))
                .tag(Tag::event(feed_v1.id))
                .tag(Tag::coordinate(&feed_coord, None)),
        )
        .await
        .unwrap();
    transport.relay(&relay).push(delete_feed).await;
    wait_until(
        || feed_live.snapshot().is_empty(),
        "NIP-09 deletion retracts feed manifest",
    )
    .await;
}

#[tokio::test]
async fn napplets_by_discovers_all_manifest_kinds_sorted_newest_and_respects_empty_authors() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = fava_with_router(Some(&relay));
    let alice = TestAccount::new("alice");
    let bob = TestAccount::new("bob");

    let snap = sign_manifest(
        &alice,
        KIND_NAPPLET_SNAPSHOT,
        None,
        Some(HASH_V1),
        "snap",
        10,
    )
    .await;
    let root = sign_manifest(&alice, KIND_NAPPLET_ROOT, None, Some(HASH_V2), "root", 20).await;
    let named = sign_manifest(
        &alice,
        KIND_NAPPLET_NAMED,
        Some("app"),
        Some(HASH_V3),
        "named",
        30,
    )
    .await;
    // Malformed snapshot (unexpected `d` tag) should be skipped without replacing Alice's root.
    let invalid_manifest = sign_manifest(
        &alice,
        KIND_NAPPLET_SNAPSHOT,
        Some("bad-d"),
        Some(HASH_V1),
        "bad",
        40,
    )
    .await;
    let text_note = alice
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_TEXT_NOTE)
                .created_at(Timestamp::from_secs(50))
                .set_content("not a napplet"),
        )
        .await
        .unwrap();
    let bobs_app = sign_manifest(
        &bob,
        KIND_NAPPLET_NAMED,
        Some("bob-app"),
        Some(HASH_V1),
        "bob",
        60,
    )
    .await;

    transport.relay(&relay).store([
        snap.clone(),
        root.clone(),
        named.clone(),
        invalid_manifest,
        text_note,
        bobs_app,
    ]);

    // Empty reactive author set opens no REQ.
    let authors = Value::new(BTreeSet::<PublicKey>::new());
    let sub = fava.napplets_by(authors.live()).sorted(By::Newest).start();
    tokio::time::sleep(Duration::from_millis(40)).await;
    assert!(transport.reqs().is_empty());
    assert!(sub.live().snapshot().is_empty());

    // Adding Alice discovers only living manifests (`15129` + `35129`), excluding `5129` snapshots,
    // newest-first, ignoring invalid/non-manifest/Bob events.
    authors.set(BTreeSet::from([alice.public_key()])).unwrap();
    let live = sub.live();
    wait_until(
        || live.snapshot().len() == 2,
        "living manifest kinds (15129 and 35129) for Alice arrive",
    )
    .await;

    let titles: Vec<Option<String>> = live
        .snapshot()
        .iter()
        .map(|(manifest, _)| manifest.title.clone())
        .collect();
    assert_eq!(
        titles,
        vec![Some("named".to_owned()), Some("root".to_owned())]
    );

    // Callers that also want `5129` snapshots compose with `fava.napplets(manifest_filter()...)`.
    let all_sub = fava
        .napplets(manifest_filter().authors(alice.public_key()))
        .sorted(By::Newest)
        .start();
    let all_live = all_sub.live();
    wait_until(
        || all_live.snapshot().len() == 3,
        "all three valid manifest kinds for Alice arrive via manifest_filter",
    )
    .await;
    let all_titles: Vec<Option<String>> = all_live
        .snapshot()
        .iter()
        .map(|(manifest, _)| manifest.title.clone())
        .collect();
    assert_eq!(
        all_titles,
        vec![
            Some("named".to_owned()),
            Some("root".to_owned()),
            Some("snap".to_owned()),
        ]
    );
}

#[tokio::test]
async fn composable_filter_discovery_and_snapshot_lineage_queries_work_live() {
    let relay = RelayUrl::parse("wss://relay.example").unwrap();
    let (fava, transport) = fava_with_router(Some(&relay));
    let alice = TestAccount::new("alice-discovery");
    let bob = TestAccount::new("bob-discovery");

    let root_coord = Coordinate::new(KIND_NAPPLET_ROOT, alice.public_key());
    let parent_coord = Coordinate::new(KIND_NAPPLET_NAMED, alice.public_key()).identifier("cal");

    let cal_app = alice
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_NAPPLET_NAMED)
                .created_at(Timestamp::from_secs(10))
                .set_content("Calendar")
                .tag(Tag::identifier("cal"))
                .tag(Tag::custom("x", [HASH_V1]))
                .tag(Tag::custom("z", ["calendar"]))
                .tag(Tag::custom("i", ["napplet:calendar/open"]))
                .tag(Tag::custom("R", ["relay"]))
                .tag(Tag::custom("title", ["Cal"])),
        )
        .await
        .unwrap();

    let feed_app = alice
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_NAPPLET_NAMED)
                .created_at(Timestamp::from_secs(20))
                .set_content("Feed")
                .tag(Tag::identifier("feed"))
                .tag(Tag::custom("x", [HASH_V2]))
                .tag(Tag::custom("z", ["feed"]))
                .tag(Tag::custom("R", ["relay"]))
                .tag(Tag::custom("title", ["Feed"])),
        )
        .await
        .unwrap();

    let snap_direct = bob
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_NAPPLET_SNAPSHOT)
                .created_at(Timestamp::from_secs(30))
                .set_content("Direct snapshot")
                .tag(Tag::custom("x", [HASH_V1]))
                .tag(Tag::custom("a", [parent_coord.to_string()]))
                .tag(Tag::custom("A", [root_coord.to_string()]))
                .tag(Tag::custom("title", ["Snap Direct"])),
        )
        .await
        .unwrap();

    let snap_root_only = bob
        .signer()
        .sign(
            EventBuilder::new()
                .kind(KIND_NAPPLET_SNAPSHOT)
                .created_at(Timestamp::from_secs(40))
                .set_content("Fork snapshot")
                .tag(Tag::custom("x", [HASH_V3]))
                .tag(Tag::custom("A", [root_coord.to_string()]))
                .tag(Tag::custom("title", ["Snap Fork"])),
        )
        .await
        .unwrap();

    transport.relay(&relay).store([
        cal_app,
        feed_app,
        snap_direct.clone(),
        snap_root_only.clone(),
    ]);

    // Filter by archetype + intent + required capability.
    let filter = napplets_filter()
        .archetypes("calendar")
        .intents("napplet:calendar/open")
        .required_capabilities("relay");
    let discovered = fava.napplets(filter).start();
    let live = discovered.live();
    wait_until(|| live.snapshot().len() == 1, "calendar napplet discovered").await;
    assert_eq!(
        live.snapshot().iter().next().unwrap().display_title(),
        Some("Cal")
    );

    // Snapshots of immediate parent (`a` tag).
    let snaps = fava.napplet_snapshots(parent_coord).start();
    let snaps_live = snaps.live();
    wait_until(
        || snaps_live.snapshot().len() == 1,
        "parent snapshot discovered",
    )
    .await;
    assert_eq!(
        snaps_live.snapshot().iter().next().unwrap().id,
        snap_direct.id
    );

    // Lineage of root (`A` tag).
    let lineage = fava.napplet_lineage(root_coord).sorted(By::Newest).start();
    let lineage_live = lineage.live();
    wait_until(
        || lineage_live.snapshot().len() == 2,
        "root lineage snapshots discovered",
    )
    .await;
    let ids: Vec<_> = lineage_live.snapshot().iter().map(|(m, _)| m.id).collect();
    assert_eq!(ids, vec![snap_root_only.id, snap_direct.id]);
}

#[tokio::test]
async fn cache_only_resolution_and_one_shot_query_work_without_relay_requests() {
    let (fava, transport) = fava_with_router(None);
    let author = TestAccount::new("offline-author");
    fava.log_in(author.signer());

    let draft = EventBuilder::new()
        .kind(KIND_NAPPLET_NAMED)
        .set_content("Offline calendar")
        .tag(Tag::identifier("calendar"))
        .tag(Tag::custom("x", [HASH_V1]))
        .tag(Tag::custom("title", ["Calendar"]));
    fava.publish(draft)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();

    let reference = NappletRef::named(author.public_key(), "calendar").unwrap();

    // Live cache-only resolution (.use_relays(false)) sends zero REQs.
    let sub = fava.napplet(&reference).use_relays(false).start();
    let live = sub.live();
    wait_until(
        || {
            live.snapshot().len() == 1
                && live.snapshot().iter().next().unwrap().artifact_hash == HASH_V1
        },
        "cached manifest resolves offline",
    )
    .await;
    assert!(transport.reqs().is_empty());

    // One-shot cache query using reference.filter().
    let events = fava.query(reference.filter()).get().unwrap();
    assert_eq!(events.len(), 1);
    let decoded = NappletManifest::from_event(&events[0]).unwrap();
    assert_eq!(decoded.title.as_deref(), Some("Calendar"));
    assert_eq!(decoded.artifact_hash, HASH_V1);
}
