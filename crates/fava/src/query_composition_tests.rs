use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use fava_event_builder::EventBuilder;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_live::Live;
use fava_primitives::RelayUrl;
use fava_primitives::{Event, PublicKey, Tag, Timestamp, public_keys};
use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
use fava_relay_pools::FavaRelayPools;
use fava_test_support::TestAccount;
use fava_transport_mock::{MockTransport, Sent};

use crate::{By, Fava, Filter, LiveQuery, Seen};

fn quiet() -> Fava {
    crate::tests::quiet_fava()
}

async fn event(author: &TestAccount, kind: u16, at: u64, tags: Vec<Tag>) -> Arc<Event> {
    Arc::new(
        author
            .sign(
                EventBuilder::new()
                    .kind(kind)
                    .created_at(Timestamp::from_secs(at))
                    .add_tags(tags)
                    .finalize(author.public_key())
                    .unwrap(),
            )
            .await,
    )
}

fn put(fava: &Fava, event: Arc<Event>) {
    fava.publish(event)
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
}

async fn until<T: Send + Sync + 'static>(mut live: Live<T>, matches: impl Fn(&T) -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches(&live.snapshot()) {
                break;
            }
            live.changed().await.expect("query stays open");
        }
    })
    .await
    .expect("composed query did not reach the expected result");
}

fn named_by(fava: &Fava, kind: u16, author: PublicKey) -> LiveQuery<PublicKey> {
    fava.subscribe(Filter::new().kinds(kind).authors(author))
        .use_relays(false)
        .flat_map(public_keys)
}

fn fact(events: usize, newest: u64, oldest: u64) -> Seen {
    Seen {
        events,
        newest: Timestamp::from_secs(newest),
        oldest: Timestamp::from_secs(oldest),
    }
}

#[derive(Clone)]
struct NoPublications;
impl PublicationStore for NoPublications {
    fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
        Ok(Vec::new())
    }
    fn save(&self, _: &PublicationRecord) -> Result<(), StoreFailure> {
        Ok(())
    }
}

fn over(transport: &MockTransport) -> Fava {
    Fava::builder(
        NoPublications,
        Arc::new(EventStore::new(MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(10000).unwrap(),
        ))),
        FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap()
}

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

async fn condition(mut matches: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !matches() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("native state did not reach the expected value");
}

fn requested(transport: &MockTransport, kind: u16) -> BTreeSet<(RelayUrl, String)> {
    transport
        .reqs()
        .into_iter()
        .filter(|(_, _, filters)| {
            filters.iter().any(|filter| {
                filter
                    .kinds
                    .as_ref()
                    .is_some_and(|kinds| kinds.contains(&kind))
            })
        })
        .map(|(relay, id, _)| (relay, id))
        .collect()
}

fn closed(transport: &MockTransport, relay: &RelayUrl, id: &str) -> bool {
    transport.sent().iter().any(|message| matches!(message,
        Sent::Close { relay: closed_relay, id: closed_id } if closed_relay == relay && closed_id == id))
}

#[tokio::test]
async fn temporary_request_view_cursors_follow_topology_with_only_a_values_holder_and_release_it() {
    use std::future::Future;
    use std::task::{Context, Poll, Waker};
    let transport = MockTransport::new();
    let fava = over(&transport);
    let (discovery, metadata) = (relay("request-view-root"), relay("request-view-child"));
    let (owner, person) = (
        TestAccount::new("request-view-owner"),
        TestAccount::new("request-view-person"),
    );
    let shown = fava
        .subscribe(Filter::new().kinds(10000).authors(owner.public_key()))
        .only_on_relays([discovery.clone()])
        .flat_map(public_keys)
        .bind_first(
            {
                let fava = fava.clone();
                let metadata = metadata.clone();
                move |person| {
                    fava.subscribe(Filter::new().kinds(10002).authors(*person))
                        .only_on_relays([metadata.clone()])
                        .flat_map(|event| [event.content.clone()])
                        .sorted(By::Newest)
                }
            },
            |person, value| (*person, value.cloned()),
        )
        .start();
    until(shown.requests(), |requests| requests.len() == 1).await;
    assert!(
        shown.requests().ptr_eq(&shown.requests()),
        "operation exposes one stable request view"
    );
    let values = shown.live();
    let mut changes = shown.requests().changes();
    drop(shown);
    let mut wait = Box::pin(changes.changed());
    assert!(
        matches!(
            wait.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ),
        "temporary getter must stay quiet, while live values retain the operation"
    );
    drop(wait);
    let initial = event(
        &owner,
        10000,
        10,
        vec![Tag::public_key(person.public_key())],
    )
    .await;
    transport.relay(&discovery).push((*initial).clone()).await;
    tokio::time::timeout(Duration::from_secs(5), changes.changed())
        .await
        .unwrap()
        .unwrap();
    condition(|| requested(&transport, 10002).len() == 1).await;
    let root_requests = requested(&transport, 10000);
    let child_requests = requested(&transport, 10002);
    drop(values);
    condition(|| {
        root_requests
            .iter()
            .chain(&child_requests)
            .all(|(relay, id)| closed(&transport, relay, id))
    })
    .await;
    assert!(
        changes.is_closed(),
        "cached request graph and cursor must not form an owner cycle"
    );
}

#[tokio::test]
async fn a_requests_only_holder_releases_cached_graph_and_actual_wire_demand_on_final_drop() {
    let transport = MockTransport::new();
    let fava = over(&transport);
    let host = relay("request-only-holder");
    let shown = fava
        .subscribe(Filter::new().kinds(9))
        .only_on_relays([host])
        .flat_map(|event| [event.content.clone()])
        .start();
    let requests = shown.requests();
    until(requests.clone(), |requests| requests.len() == 1).await;
    condition(|| requested(&transport, 9).len() == 1).await;
    let opened = requested(&transport, 9);
    let changes = requests.changes();
    drop(shown);
    assert!(
        opened
            .iter()
            .all(|(relay, id)| !closed(&transport, relay, id)),
        "requests-only holder retains actual operation"
    );
    drop(requests);
    condition(|| {
        opened
            .iter()
            .all(|(relay, id)| closed(&transport, relay, id))
    })
    .await;
    assert!(changes.is_closed());
}

fn content(fava: &Fava, kind: u16, author: PublicKey) -> LiveQuery<String> {
    fava.subscribe(Filter::new().kinds(kind).authors(author))
        .use_relays(false)
        .flat_map(|event| [event.content.clone()])
}

#[tokio::test]
async fn union_deduplicates_overlapping_event_witnesses_and_updates_witness_only_changes() {
    let fava = quiet();
    let (alice, bob, x) = (
        TestAccount::new("union-witness-alice"),
        TestAccount::new("union-witness-bob"),
        TestAccount::new("union-witness-x"),
    );
    let all = fava
        .subscribe(Filter::new().kinds(10000))
        .use_relays(false)
        .flat_map(public_keys);
    let from_alice = named_by(&fava, 10000, alice.public_key());
    let shown = all.union(from_alice).sorted(By::Count).start();
    put(
        &fava,
        event(&alice, 10000, 10, vec![Tag::public_key(x.public_key())]).await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [(x.public_key(), fact(1, 10, 10))]
    })
    .await;

    put(
        &fava,
        event(&bob, 10000, 20, vec![Tag::public_key(x.public_key())]).await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [(x.public_key(), fact(2, 20, 10))]
    })
    .await;
    put(&fava, event(&alice, 10000, 30, vec![]).await);
    until(shown.live(), |rows| {
        rows.as_slice() == [(x.public_key(), fact(1, 20, 20))]
    })
    .await;
}

#[tokio::test]
async fn projection_counts_one_event_once_when_multiple_inputs_collapse_and_caches_unchanged_values()
 {
    let fava = quiet();
    let (alice, bob, x, y) = (
        TestAccount::new("project-alice"),
        TestAccount::new("project-bob"),
        TestAccount::new("project-x"),
        TestAccount::new("project-y"),
    );
    let calls = Arc::new(AtomicUsize::new(0));
    let shown = fava
        .subscribe(Filter::new().kinds(10000))
        .use_relays(false)
        .flat_map(public_keys)
        .flat_map({
            let calls = Arc::clone(&calls);
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
                ["one".to_owned()]
            }
        })
        .sorted(By::Count)
        .start();
    put(
        &fava,
        event(
            &alice,
            10000,
            10,
            vec![
                Tag::public_key(x.public_key()),
                Tag::public_key(y.public_key()),
            ],
        )
        .await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [("one".to_owned(), fact(1, 10, 10))]
    })
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);

    put(
        &fava,
        event(&bob, 10000, 20, vec![Tag::public_key(x.public_key())]).await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [("one".to_owned(), fact(2, 20, 10))]
    })
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    put(
        &fava,
        event(
            &alice,
            10000,
            30,
            vec![
                Tag::public_key(x.public_key()),
                Tag::public_key(y.public_key()),
            ],
        )
        .await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [("one".to_owned(), fact(2, 30, 20))]
    })
    .await;
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn keyed_matching_reacts_to_selection_keys_while_the_relation_event_stays_selected() {
    let fava = quiet();
    let (owner, host, x, y, z) = (
        TestAccount::new("keyed-owner"),
        TestAccount::new("keyed-host"),
        TestAccount::new("keyed-x"),
        TestAccount::new("keyed-y"),
        TestAccount::new("keyed-z"),
    );
    let people = named_by(&fava, 10001, owner.public_key());
    let rows =
        named_by(&fava, 10000, host.public_key()).flat_map(|key| [(*key, "room".to_owned())]);
    let shown = rows.intersect_by(people, |(person, _)| *person).start();
    put(
        &fava,
        event(
            &host,
            10000,
            10,
            vec![
                Tag::public_key(x.public_key()),
                Tag::public_key(y.public_key()),
                Tag::public_key(z.public_key()),
            ],
        )
        .await,
    );
    put(
        &fava,
        event(&owner, 10001, 20, vec![Tag::public_key(x.public_key())]).await,
    );
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(x.public_key(), "room".to_owned())])
    })
    .await;

    put(
        &fava,
        event(&owner, 10001, 30, vec![Tag::public_key(y.public_key())]).await,
    );
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(y.public_key(), "room".to_owned())])
    })
    .await;
}

#[tokio::test]
async fn keyed_matching_accepts_plain_live_values_without_an_artificial_event_query() {
    let fava = quiet();
    let (host, x, y) = (
        TestAccount::new("plain-key-host"),
        TestAccount::new("plain-key-x"),
        TestAccount::new("plain-key-y"),
    );
    let keys = fava_live::Value::new(BTreeSet::from([x.public_key()]));
    let shown = named_by(&fava, 10000, host.public_key())
        .flat_map(|person| [(*person, "row".to_owned())])
        .intersect_by(keys.live(), |(person, _)| *person)
        .start();
    put(
        &fava,
        event(
            &host,
            10000,
            10,
            vec![
                Tag::public_key(x.public_key()),
                Tag::public_key(y.public_key()),
            ],
        )
        .await,
    );
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(x.public_key(), "row".to_owned())])
    })
    .await;
    keys.set(BTreeSet::from([y.public_key()])).unwrap();
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(y.public_key(), "row".to_owned())])
    })
    .await;
}

#[tokio::test]
async fn left_enrichment_keeps_unknown_rows_and_uses_native_newest_child_and_exact_witnesses() {
    let fava = quiet();
    let (owner, bob, carol) = (
        TestAccount::new("bind-owner"),
        TestAccount::new("bind-bob"),
        TestAccount::new("bind-carol"),
    );
    let shown = named_by(&fava, 10000, owner.public_key())
        .bind_first(
            {
                let fava = fava.clone();
                move |person| content(&fava, 10002, *person).sorted(By::Newest)
            },
            |person, metadata| (*person, metadata.cloned()),
        )
        .sorted(By::Newest)
        .start();
    put(
        &fava,
        event(&owner, 10000, 10, vec![Tag::public_key(bob.public_key())]).await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [((bob.public_key(), None), fact(1, 10, 10))]
    })
    .await;

    let metadata = |at, text: &str| {
        let builder = EventBuilder::new()
            .kind(10002)
            .created_at(Timestamp::from_secs(at))
            .set_content(text);
        builder.finalize(bob.public_key()).unwrap()
    };
    put(&fava, Arc::new(bob.sign(metadata(200, "new")).await));
    until(shown.live(), |rows| {
        rows.as_slice() == [((bob.public_key(), Some("new".to_owned())), fact(2, 200, 10))]
    })
    .await;
    let old = Arc::new(bob.sign(metadata(100, "old")).await);
    put(&fava, Arc::clone(&old));
    condition(|| {
        fava.query(Filter::new().kinds(10002))
            .get()
            .unwrap()
            .iter()
            .all(|event| event.id != old.id)
    })
    .await;
    assert_eq!(shown.live().snapshot()[0].0.1.as_deref(), Some("new"));
    put(&fava, Arc::new(bob.sign(metadata(300, "newest")).await));
    until(shown.live(), |rows| {
        rows.as_slice()
            == [(
                (bob.public_key(), Some("newest".to_owned())),
                fact(2, 300, 10),
            )]
    })
    .await;

    put(
        &fava,
        event(&owner, 10000, 20, vec![Tag::public_key(carol.public_key())]).await,
    );
    until(shown.live(), |rows| {
        rows.as_slice() == [((carol.public_key(), None), fact(1, 20, 20))]
    })
    .await;
}

#[tokio::test]
async fn bind_requests_view_tracks_children_and_last_live_holder_releases_all_owned_demand() {
    let transport = MockTransport::new();
    let fava = over(&transport);
    let (discovery, a, b) = (relay("bind-discovery"), relay("bind-a"), relay("bind-b"));
    let (owner, first, second) = (
        TestAccount::new("bind-release-owner"),
        TestAccount::new("bind-release-first"),
        TestAccount::new("bind-release-second"),
    );
    let query = fava
        .subscribe(Filter::new().kinds(10000).authors(owner.public_key()))
        .only_on_relays([discovery.clone()])
        .flat_map(public_keys);
    let shown = query
        .bind_first(
            {
                let (fava, a, b, first) = (fava.clone(), a.clone(), b.clone(), first.public_key());
                move |person| {
                    fava.subscribe(Filter::new().kinds(10002).authors(*person))
                        .only_on_relays([if *person == first {
                            a.clone()
                        } else {
                            b.clone()
                        }])
                        .flat_map(|event| [event.content.clone()])
                        .sorted(By::Newest)
                }
            },
            |person, value| (*person, value.cloned()),
        )
        .start();
    let requests = shown.requests();
    condition(|| requested(&transport, 10000).len() == 1).await;
    let initial = event(&owner, 10000, 10, vec![Tag::public_key(first.public_key())]).await;
    transport.relay(&discovery).push((*initial).clone()).await;
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(first.public_key(), None)])
    })
    .await;
    until(requests.clone(), |requests| {
        requests.iter().any(|request| request.relay.url() == &a)
    })
    .await;
    condition(|| {
        requested(&transport, 10002)
            .iter()
            .any(|(host, _)| host == &a)
    })
    .await;
    let a_ids = requested(&transport, 10002);

    let replacement = event(
        &owner,
        10000,
        20,
        vec![Tag::public_key(second.public_key())],
    )
    .await;
    transport
        .relay(&discovery)
        .push((*replacement).clone())
        .await;
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(second.public_key(), None)])
    })
    .await;
    until(requests.clone(), |requests| {
        requests.iter().any(|request| request.relay.url() == &b)
            && requests.iter().all(|request| request.relay.url() != &a)
    })
    .await;
    condition(|| {
        a_ids
            .iter()
            .all(|(relay, id)| closed(&transport, relay, id))
    })
    .await;
    assert!(
        requests
            .snapshot()
            .iter()
            .any(|request| request.relay.url() == &discovery),
        "removing child A did not stop discovery"
    );
    condition(|| {
        requested(&transport, 10000)
            .iter()
            .any(|(relay, id)| !closed(&transport, relay, id))
    })
    .await;

    let empty = event(&owner, 10000, 30, vec![]).await;
    transport.relay(&discovery).push((*empty).clone()).await;
    until(shown.live(), BTreeSet::is_empty).await;
    until(requests.clone(), |requests| {
        requests
            .iter()
            .all(|request| request.relay.url() == &discovery)
            && !requests.is_empty()
    })
    .await;
    let again = event(&owner, 10000, 40, vec![Tag::public_key(first.public_key())]).await;
    transport.relay(&discovery).push((*again).clone()).await;
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(first.public_key(), None)])
    })
    .await;

    let live = shown.live();
    let last = live.clone();
    drop(shown);
    drop(live);
    drop(requests);
    let while_held = event(
        &owner,
        10000,
        50,
        vec![Tag::public_key(second.public_key())],
    )
    .await;
    transport
        .relay(&discovery)
        .push((*while_held).clone())
        .await;
    until(last.clone(), |rows| {
        *rows == BTreeSet::from([(second.public_key(), None)])
    })
    .await;
    condition(|| {
        requested(&transport, 10002)
            .iter()
            .any(|(relay, id)| relay == &b && !closed(&transport, relay, id))
    })
    .await;
    let active: BTreeSet<_> = requested(&transport, 10000)
        .into_iter()
        .chain(requested(&transport, 10002))
        .filter(|(relay, id)| !closed(&transport, relay, id))
        .collect();
    assert!(!active.is_empty());
    drop(last);
    condition(|| {
        active
            .iter()
            .all(|(relay, id)| closed(&transport, relay, id))
    })
    .await;
}

fn identifier(event: &Event) -> Vec<String> {
    event
        .tags
        .iter()
        .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "d"))
        .filter_map(|tag| tag.as_slice().get(1).cloned())
        .collect()
}

#[tokio::test]
async fn captured_ancestor_queries_keep_their_scope_through_projection_union_order_and_independent_roots()
 {
    let transport = MockTransport::new();
    let fava = over(&transport);
    let (discovery_a, discovery_b, host) =
        (relay("scope-a"), relay("scope-b"), relay("scope-host"));
    let (root_a, root_b, alice, bob) = (
        TestAccount::new("scope-root-a"),
        TestAccount::new("scope-root-b"),
        TestAccount::new("scope-alice"),
        TestAccount::new("scope-bob"),
    );
    let a_people = event(
        &root_a,
        10000,
        10,
        vec![Tag::public_key(alice.public_key())],
    )
    .await;
    let b_people = event(&root_b, 10000, 10, vec![Tag::public_key(bob.public_key())]).await;
    let a_key = event(&alice, 10001, 20, vec![Tag::parse(["d", "alpha"]).unwrap()]).await;
    let b_key = event(&bob, 10001, 20, vec![Tag::parse(["d", "beta"]).unwrap()]).await;
    transport
        .relay(&discovery_a)
        .store([(*a_people).clone(), (*a_key).clone()]);
    transport
        .relay(&discovery_b)
        .store([(*b_people).clone(), (*b_key).clone()]);
    let meta = |person: &TestAccount, name: &str| {
        EventBuilder::new()
            .kind(10002)
            .created_at(Timestamp::from_secs(30))
            .set_content(name)
            .finalize(person.public_key())
            .unwrap()
    };
    transport.relay(&host).store([
        alice.sign(meta(&alice, "alice")).await,
        bob.sign(meta(&bob, "bob")).await,
    ]);
    let people = fava
        .subscribe(Filter::new().kinds(10000))
        .flat_map(public_keys);
    let keys = fava
        .subscribe(Filter::new().kinds(10001).authors(people.clone()))
        .flat_map(identifier)
        .flat_map(|key| [key.clone()]);
    let enriched = keys.bind_first(
        {
            let (fava, people, host) = (fava.clone(), people.clone(), host.clone());
            move |_| {
                fava.subscribe(Filter::new().kinds(10002).authors(people.clone()))
                    .only_on_relays([host.clone()])
                    .flat_map(|event| [event.content.clone()])
                    .sorted(By::Newest)
            }
        },
        |key, metadata| (key.clone(), metadata.cloned()),
    );
    let a = enriched.clone().only_on_relays([discovery_a.clone()]);
    let b = enriched.only_on_relays([discovery_b.clone()]);
    let a_root = a.clone().start();
    let b_root = b.clone().start();
    let ab = a.clone().union(b.clone()).start();
    let ba = b.union(a).start();
    let only_a = BTreeSet::from([("alpha".to_owned(), Some("alice".to_owned()))]);
    let only_b = BTreeSet::from([("beta".to_owned(), Some("bob".to_owned()))]);
    until(a_root.live(), |rows| *rows == only_a).await;
    until(b_root.live(), |rows| *rows == only_b).await;
    let both: BTreeSet<_> = only_a.union(&only_b).cloned().collect();
    until(ab.live(), |rows| *rows == both).await;
    until(ba.live(), |rows| *rows == both).await;
    assert!(
        transport
            .reqs()
            .iter()
            .all(|(relay, _, filters)| relay != &host
                || filters.iter().all(|filter| !filter
                    .kinds
                    .as_ref()
                    .is_some_and(|kinds| kinds.contains(&10000))))
    );
    a_root.stop();
    assert_eq!(*b_root.live().snapshot(), only_b);
    assert_eq!(*ab.live().snapshot(), both);
    let changed = event(&bob, 10001, 40, vec![Tag::parse(["d", "gamma"]).unwrap()]).await;
    transport.relay(&discovery_b).push((*changed).clone()).await;
    let changed_b = BTreeSet::from([("gamma".to_owned(), Some("bob".to_owned()))]);
    until(b_root.live(), |rows| *rows == changed_b).await;
    let changed_both: BTreeSet<_> = only_a.union(&changed_b).cloned().collect();
    until(ab.live(), |rows| *rows == changed_both).await;
    until(ba.live(), |rows| *rows == changed_both).await;
}

#[tokio::test]
async fn start_closed_suppresses_deep_explicit_relay_settings_without_stopping_borrowed_discovery()
{
    let transport = MockTransport::new();
    let fava = over(&transport);
    let (discovery, forbidden) = (relay("closed-discovery"), relay("closed-forbidden"));
    let owner = TestAccount::new("closed-owner");
    let people = fava
        .subscribe(Filter::new().kinds(10000).authors(owner.public_key()))
        .flat_map(public_keys);
    let keys = people.clone().flat_map(|key| [*key]);
    let descriptions = keys
        .only_on_relays([discovery.clone()])
        .subscriptions({
            let (fava, people, forbidden) = (fava.clone(), people.clone(), forbidden.clone());
            move |_| {
                let deep = fava
                    .subscribe(Filter::new().kinds(10002))
                    .use_relays(true)
                    .only_on_relays([forbidden.clone()])
                    .flat_map(public_keys);
                let inner = fava
                    .subscribe(Filter::new().kinds(10001).authors(deep))
                    .use_relays(true)
                    .only_on_relays([forbidden.clone()])
                    .flat_map(public_keys);
                fava.subscribe(
                    Filter::new()
                        .kinds(1)
                        .authors(people.clone())
                        .pubkeys(inner),
                )
                .only_on_relays([forbidden.clone()])
            }
        })
        .start();
    condition(|| !requested(&transport, 10000).is_empty()).await;
    let child = descriptions.builder(&owner.public_key()).start_closed();
    assert!(child.requests().snapshot().is_empty());
    assert!(
        child
            .owner
            .nested
            .subscriptions()
            .iter()
            .all(|subscription| subscription.requests().snapshot().is_empty())
    );
    assert_eq!(transport.relay(&forbidden).connects(), 0);
    child.stop();
    assert!(
        descriptions
            .requests()
            .snapshot()
            .iter()
            .any(|request| request.relay.url() == &discovery)
    );
    assert!(
        requested(&transport, 10000)
            .iter()
            .all(|(relay, id)| !closed(&transport, relay, id))
    );
    assert!(
        transport
            .sent()
            .iter()
            .all(|message| !matches!(message, Sent::Req { relay, .. } if relay == &forbidden))
    );
}

#[tokio::test]
async fn closing_a_bound_graph_still_tracks_cache_values_and_future_children_start_closed_then_stop_freezes()
 {
    let transport = MockTransport::new();
    let fava = over(&transport);
    let (discovery, a, b) = (
        relay("future-discovery"),
        relay("future-a"),
        relay("future-b"),
    );
    let (owner, first, second) = (
        TestAccount::new("future-owner"),
        TestAccount::new("future-first"),
        TestAccount::new("future-second"),
    );
    let shown = fava
        .subscribe(Filter::new().kinds(10000).authors(owner.public_key()))
        .only_on_relays([discovery.clone()])
        .flat_map(public_keys)
        .bind_first(
            {
                let (fava, a, b, first) = (fava.clone(), a.clone(), b.clone(), first.public_key());
                move |person| {
                    fava.subscribe(Filter::new().kinds(10002).authors(*person))
                        .use_relays(true)
                        .only_on_relays([if *person == first {
                            a.clone()
                        } else {
                            b.clone()
                        }])
                        .flat_map(|event| [event.content.clone()])
                        .sorted(By::Newest)
                }
            },
            |person, metadata| (*person, metadata.cloned()),
        )
        .start();
    condition(|| !requested(&transport, 10000).is_empty()).await;
    let initial = event(&owner, 10000, 10, vec![Tag::public_key(first.public_key())]).await;
    transport.relay(&discovery).push((*initial).clone()).await;
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(first.public_key(), None)])
    })
    .await;
    shown.close();
    assert!(shown.requests().snapshot().is_empty());

    let next = event(
        &owner,
        10000,
        20,
        vec![Tag::public_key(second.public_key())],
    )
    .await;
    fava.publish(next)
        .only_on_relays([discovery.clone()])
        .start()
        .unwrap();
    until(shown.live(), |rows| {
        *rows == BTreeSet::from([(second.public_key(), None)])
    })
    .await;
    assert_eq!(transport.relay(&b).connects(), 0);
    assert!(shown.requests().snapshot().is_empty());

    shown.stop();
    let stopped = event(&owner, 10000, 30, vec![Tag::public_key(first.public_key())]).await;
    fava.publish(Arc::clone(&stopped))
        .only_on_relays([discovery])
        .start()
        .unwrap();
    condition(|| {
        fava.query(Filter::new().kinds(10000))
            .get()
            .unwrap()
            .iter()
            .any(|event| event.id == stopped.id)
    })
    .await;
    assert_eq!(
        *shown.live().snapshot(),
        BTreeSet::from([(second.public_key(), None)])
    );
}

/// Compilation harness for the consumer fragments in the query-composition README sections.
/// Ordinary inputs live here so the README itself needs no imports or test setup.
#[tokio::test]
async fn readme_query_composition_fragments_use_the_native_interfaces() {
    let fava = quiet();
    let owner = TestAccount::new("readme-composition").public_key();
    let reviewers = named_by(&fava, 10000, owner);
    let authors = named_by(&fava, 10001, owner);
    let people = reviewers.union(authors);
    let tagged_rows =
        named_by(&fava, 10002, owner).flat_map(|person| [(*person, "tag".to_owned())]);
    let matched = tagged_rows.intersect_by(people, |(person, _)| *person);
    let tags = matched
        .flat_map(|(_, tag)| [tag.clone()])
        .sorted(By::Count)
        .start();
    for (tag, seen) in tags.live().snapshot().iter() {
        println!("{tag}: {} events", seen.events);
    }

    let people = named_by(&fava, 10000, owner);
    let reads = fava.clone();
    let latest = people
        .bind_first(
            move |person| {
                reads
                    .subscribe(Filter::new().kinds(1).authors(*person))
                    .flat_map(|event| [event.content.clone()])
                    .sorted(By::Newest)
            },
            |person, text| (*person, text.cloned()),
        )
        .start();
    for (person, text) in latest.live().snapshot().iter() {
        println!("{person}: {text:?}");
    }

    let people = named_by(&fava, 10000, owner);
    let reads = fava.clone();
    let sources = people.subscriptions(move |person| {
        reads.subscribe(Filter::new().kinds(1).authors(*person).limit(20))
    });
    let discovery = sources.start();
    for person in discovery.keys().snapshot().iter() {
        println!("selected: {person}");
    }
    assert!(discovery.keys().snapshot().is_empty());
}
