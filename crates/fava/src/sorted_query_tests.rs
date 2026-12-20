//! The mapping functions as `flat_map` arguments, and `sorted` queries: the order, the numbers
//! beside each value, and the set a filter field takes.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_builder::EventBuilder;
use fava_primitives::{
    Coordinate, Event, EventId, KIND_TEXT_NOTE, PublicKey, Tag, Timestamp, authors, coordinates,
    event_ids, hashtags, identifier, ids, public_keys,
};
use fava_test_support::TestAccount;

use crate::*;

/// A replaceable kind: an author's newer one replaces their older one, which removes it.
const LIST: u16 = 10000;

fn quiet() -> Fava {
    crate::tests::quiet_fava()
}

fn id(byte: u8) -> EventId {
    EventId::from_byte_array([byte; 32])
}

async fn naming(author: &TestAccount, at: u64, tags: Vec<Tag>) -> Arc<Event> {
    let event = EventBuilder::new()
        .kind(LIST)
        .add_tags(tags)
        .created_at(Timestamp::from_secs(at))
        .finalize(author.public_key())
        .unwrap();
    Arc::new(author.sign(event).await)
}

async fn naming_events(author: &TestAccount, at: u64, named: &[EventId]) -> Arc<Event> {
    naming(author, at, named.iter().map(|id| Tag::event(*id)).collect()).await
}

fn publish(fava: &Fava, event: &Arc<Event>) {
    fava.publish(Arc::clone(event))
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
}

async fn wait_until(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(3), async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the condition did not hold within 3 seconds");
}

fn seen(events: usize, newest: u64, oldest: u64) -> Seen {
    Seen {
        events,
        newest: Timestamp::from_secs(newest),
        oldest: Timestamp::from_secs(oldest),
    }
}

/// The lists of every author, read locally, mapped by `f`.
fn lists<V: Ord + Clone + Send + Sync + 'static>(
    fava: &Fava,
    f: fn(&Event) -> Vec<V>,
) -> LiveQuery<V> {
    fava.subscribe(Filter::new().kinds(LIST))
        .use_relays(false)
        .flat_map(f)
}

async fn settles_to<V, T>(started: &ValueSubscription<V, T>, expected: T)
where
    V: Ord + Clone + Send + Sync + 'static,
    T: PartialEq + std::fmt::Debug + Send + Sync + 'static,
{
    let live = started.live();
    wait_until(|| *live.snapshot() == expected).await;
}

#[tokio::test]
async fn the_mapping_functions_are_flat_map_arguments() {
    let fava = quiet();
    let author = TestAccount::new("sq-map");
    let followed = TestAccount::new("sq-map-p").public_key();
    let coordinate = Coordinate {
        kind: 30023,
        public_key: followed,
        identifier: "post".to_owned(),
    };
    let list = naming(
        &author,
        5,
        vec![
            Tag::event(id(7)),
            Tag::public_key(followed),
            Tag::hashtag("nostr"),
            Tag::identifier("list-name"),
            Tag::coordinate(&coordinate, None),
        ],
    )
    .await;
    publish(&fava, &list);
    let everything = || fava.subscribe(Filter::new().kinds(LIST)).use_relays(false);

    let by_id = everything().flat_map(ids).start();
    settles_to(&by_id, BTreeSet::from([list.id])).await;
    let by_author = everything().flat_map(authors).start();
    settles_to(&by_author, BTreeSet::from([author.public_key()])).await;
    let by_event = everything().flat_map(event_ids).start();
    settles_to(&by_event, BTreeSet::from([id(7)])).await;
    let by_key = everything().flat_map(public_keys).start();
    settles_to(&by_key, BTreeSet::from([followed])).await;
    let by_tag = everything().flat_map(hashtags).start();
    settles_to(&by_tag, BTreeSet::from(["nostr".to_owned()])).await;
    let by_name = everything().flat_map(identifier).start();
    settles_to(&by_name, BTreeSet::from(["list-name".to_owned()])).await;
    let by_coordinate = everything().flat_map(coordinates).start();
    settles_to(&by_coordinate, BTreeSet::from([coordinate])).await;
}

#[tokio::test]
async fn sorted_lists_values_in_the_order_asked_with_their_numbers() {
    let fava = quiet();
    let (alice, bob, carol) = (
        TestAccount::new("sq-a"),
        TestAccount::new("sq-b"),
        TestAccount::new("sq-c"),
    );
    // Two events name `n` (at 10 and 30); one names `m` (at 20); `m` sorts before `n`.
    let (m, n) = (id(1), id(2));
    publish(&fava, &naming_events(&alice, 10, &[n]).await);
    let bobs = naming_events(&bob, 30, &[n]).await;
    publish(&fava, &bobs);
    publish(&fava, &naming_events(&carol, 20, &[m]).await);

    let reposted = lists(&fava, event_ids);
    let by_count = reposted.clone().sorted(By::Count).start();
    let by_newest = reposted.clone().sorted(By::Newest).start();
    let by_oldest = reposted.sorted(By::Oldest).start();
    settles_to(&by_count, vec![(n, seen(2, 30, 10)), (m, seen(1, 20, 20))]).await;
    settles_to(&by_newest, vec![(n, seen(2, 30, 10)), (m, seen(1, 20, 20))]).await;
    settles_to(&by_oldest, vec![(n, seen(2, 30, 10)), (m, seen(1, 20, 20))]).await;

    // Bob's newer list names nothing: `n` is named by one event now, at 10. Counts tie, so the
    // value's own order decides; `m` was named more recently and `n` first.
    publish(&fava, &naming_events(&bob, 31, &[]).await);
    settles_to(&by_count, vec![(m, seen(1, 20, 20)), (n, seen(1, 10, 10))]).await;
    settles_to(&by_newest, vec![(m, seen(1, 20, 20)), (n, seen(1, 10, 10))]).await;
    settles_to(&by_oldest, vec![(n, seen(1, 10, 10)), (m, seen(1, 20, 20))]).await;
}

#[tokio::test]
async fn a_sorted_query_gives_its_set_for_a_filter_field() {
    let fava = quiet();
    let (alice, bob) = (TestAccount::new("sq-fa"), TestAccount::new("sq-fb"));
    let (first, second) = (
        Arc::new(alice.note("first", 1).await),
        Arc::new(alice.note("second", 2).await),
    );
    publish(&fava, &first);
    publish(&fava, &second);
    let reposted = lists(&fava, event_ids).sorted(By::Count).start();

    let held: Arc<Mutex<BTreeSet<EventId>>> = Arc::default();
    let _feed = fava
        .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).ids(reposted.set()))
        .use_relays(false)
        .on_change({
            let held = Arc::clone(&held);
            move |change| {
                let mut held = held.lock().unwrap();
                for id in change.removed {
                    held.remove(&id);
                }
                for event in change.added_or_updated {
                    held.insert(event.id);
                }
            }
        })
        .start();

    publish(&fava, &naming_events(&bob, 3, &[first.id]).await);
    wait_until(|| *held.lock().unwrap() == BTreeSet::from([first.id])).await;
    publish(&fava, &naming_events(&bob, 4, &[first.id, second.id]).await);
    wait_until(|| *held.lock().unwrap() == BTreeSet::from([first.id, second.id])).await;

    // A second event naming the same note moves the numbers and not the set.
    let set_revision = reposted.set().revision();
    let carol = TestAccount::new("sq-fc");
    publish(&fava, &naming_events(&carol, 5, &[first.id]).await);
    settles_to(
        &reposted,
        vec![(first.id, seen(2, 5, 4)), (second.id, seen(1, 4, 4))],
    )
    .await;
    assert_eq!(reposted.set().revision(), set_revision);
    assert_eq!(
        *reposted.set().snapshot(),
        BTreeSet::from([first.id, second.id])
    );
}

#[tokio::test]
async fn a_sorted_without_orders_the_first_parts_values_that_remain() {
    let fava = quiet();
    let (alice, bob) = (TestAccount::new("sq-wa"), TestAccount::new("sq-wb"));
    let (m, n, o) = (id(1), id(2), id(3));
    publish(&fava, &naming_events(&alice, 1, &[n, o]).await);
    publish(&fava, &naming_events(&bob, 2, &[n, m]).await);

    let remaining = lists(&fava, event_ids)
        .without(BTreeSet::from([o]))
        .sorted(By::Count)
        .start();
    settles_to(&remaining, vec![(n, seen(2, 2, 1)), (m, seen(1, 2, 2))]).await;
    assert_eq!(*remaining.set().snapshot(), BTreeSet::from([m, n]));
}

#[tokio::test]
async fn a_public_key_query_sorts_too() {
    let fava = quiet();
    let author = TestAccount::new("sq-k");
    let followed: PublicKey = TestAccount::new("sq-kp").public_key();
    publish(
        &fava,
        &naming(&author, 3, vec![Tag::public_key(followed)]).await,
    );
    let keys = lists(&fava, public_keys).sorted(By::Newest).start();
    settles_to(&keys, vec![(followed, seen(1, 3, 3))]).await;
}

#[tokio::test]
async fn sorted_query_forwards_relay_session_and_cache_settings() {
    let transport = fava_transport_mock::MockTransport::new();
    let cache = Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).unwrap(),
        ),
    ));
    let fava = Fava::builder(
        crate::tests::memory_publication_store(),
        cache,
        fava_relay_pools::FavaRelayPools::builder(Arc::new(transport.clone())),
    )
    .build()
    .unwrap();
    let author = TestAccount::new("sq-chain");
    let target = id(9);
    let exclusive = RelayUrl::parse("wss://sorted-only.example").unwrap();
    let ignored = RelayUrl::parse("wss://sorted-on.example").unwrap();

    // Seed cache locally (not on `exclusive`).
    let cached = naming_events(&author, 10, &[target]).await;
    fava.publish(Arc::clone(&cached))
        .only_on_relays([ignored.clone()])
        .start()
        .unwrap();

    // Chain all setters on SortedQuery before `.start()`:
    // `only_on_relays` wins over `on_relays`, `skip_cache` skips stored events,
    // `use_relays(true)` opens a REQ on `exclusive`, and `with_session` applies cleanly.
    let started = fava
        .subscribe(Filter::new().kinds(LIST))
        .flat_map(event_ids)
        .sorted(By::Count)
        .on_relays([ignored.clone()])
        .only_on_relays([exclusive.clone()])
        .use_relays(true)
        .with_session(author.public_key())
        .skip_cache()
        .start();

    assert!(started.live().snapshot().is_empty());
    wait_until(|| !transport.reqs().is_empty()).await;
    assert!(transport.reqs().iter().all(|(url, _, _)| *url == exclusive));
    transport.relay(&exclusive).push((*cached).clone()).await;
    settles_to(&started, vec![(target, seen(1, 10, 10))]).await;
}
