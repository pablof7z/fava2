//! Nested queries over a list that is not kind 3: kind 10000, whose `p` rows name the authors a
//! note query reads.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_builder::{Draft, EventBuilder};
use fava_primitives::{Event, EventId, Kind, PublicKey, RelayUrl, Tag, Timestamp};
use fava_test_support::TestAccount;

use crate::*;

const LIST: u16 = 10000;

fn quiet() -> Fava {
    crate::tests::quiet_fava()
}

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

/// The keys a list names: its `p` rows.
fn keys(list: &Event) -> Vec<PublicKey> {
    list.tags.public_keys().collect()
}

async fn list(author: &TestAccount, at: u64, named: &[PublicKey]) -> Arc<Event> {
    let event = EventBuilder::new()
        .kind(Kind::from(LIST))
        .add_tags(named.iter().map(|key| Tag::public_key(*key)))
        .created_at(Timestamp::from_secs(at))
        .finalize(author.public_key())
        .unwrap();
    Arc::new(author.sign(event).await)
}

async fn note(author: &TestAccount, at: u64) -> Arc<Event> {
    Arc::new(author.note(&format!("note {at}"), at).await)
}

/// The list query: the keys named by the lists of `authors`, read locally.
fn named_by(fava: &Fava, authors: impl Values<PublicKey>) -> LiveQuery<PublicKey> {
    fava.subscribe(Filter::new().kinds(Kind::from(LIST)).authors(authors))
        .use_relays(false)
        .flat_map(keys)
}

/// The ids of the events an outer subscription holds, kept by its `on_change`.
#[derive(Clone, Default)]
struct Held(Arc<Mutex<BTreeSet<EventId>>>);
impl Held {
    fn on_change(&self) -> impl Fn(ObservationChange) + Send + Sync + 'static {
        let held = Arc::clone(&self.0);
        move |change| {
            let mut held = held.lock().unwrap();
            for id in change.removed {
                held.remove(&id);
            }
            for event in change.added_or_updated {
                held.insert(event.id);
            }
        }
    }
    async fn is(&self, expected: &[&Arc<Event>]) {
        let expected: BTreeSet<EventId> = expected.iter().map(|event| event.id).collect();
        wait_until(|| *self.0.lock().unwrap() == expected).await;
    }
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

fn publish(fava: &Fava, event: &Arc<Event>) {
    fava.publish(Arc::clone(event)).start().unwrap();
}

async fn settled<V: Ord + Clone + Send + Sync + 'static>(
    started: &ValueSubscription<V>,
    expected: &[V],
) {
    let expected: BTreeSet<V> = expected.iter().cloned().collect();
    let live = started.live();
    wait_until(|| *live.snapshot() == expected).await;
}

#[tokio::test]
async fn a_query_result_in_a_field_selects_by_the_values_it_gives_and_follows_the_list() {
    let fava = quiet();
    let (owner, bob, carol) = (
        TestAccount::new("lq-a"),
        TestAccount::new("lq-b"),
        TestAccount::new("lq-c"),
    );
    let held = Held::default();
    let _notes = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::TEXT_NOTE)
                .authors(named_by(&fava, owner.public_key())),
        )
        .use_relays(false)
        .on_change(held.on_change())
        .start();
    let (from_bob, from_carol) = (note(&bob, 1).await, note(&carol, 2).await);
    publish(&fava, &from_bob);
    publish(&fava, &from_carol);
    held.is(&[]).await;

    publish(&fava, &list(&owner, 1, &[bob.public_key()]).await);
    held.is(&[&from_bob]).await;

    // A newer list replaces the older one: bob leaves, carol joins, and her stored note arrives.
    publish(&fava, &list(&owner, 2, &[carol.public_key()]).await);
    held.is(&[&from_carol]).await;
}

#[tokio::test]
async fn the_current_account_switches_every_level() {
    let fava = quiet();
    let (alice, bob, x, y) = (
        TestAccount::new("lq-sa"),
        TestAccount::new("lq-sb"),
        TestAccount::new("lq-sx"),
        TestAccount::new("lq-sy"),
    );
    publish(&fava, &list(&alice, 1, &[x.public_key()]).await);
    publish(&fava, &list(&bob, 1, &[y.public_key()]).await);
    let (from_x, from_y) = (note(&x, 1).await, note(&y, 2).await);
    publish(&fava, &from_x);
    publish(&fava, &from_y);
    let held = Held::default();
    let _notes = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::TEXT_NOTE)
                .authors(named_by(&fava, fava.current_pubkey())),
        )
        .use_relays(false)
        .on_change(held.on_change())
        .start();
    held.is(&[]).await;
    fava.log_in(alice.signer());
    held.is(&[&from_x]).await;
    fava.log_in(bob.signer());
    held.is(&[&from_y]).await;
    fava.log_out();
    held.is(&[]).await;
}

#[tokio::test]
async fn start_reads_the_set_and_stop_ends_it() {
    let fava = quiet();
    let (owner, bob, carol) = (
        TestAccount::new("lq-ra"),
        TestAccount::new("lq-rb"),
        TestAccount::new("lq-rc"),
    );
    let started = named_by(&fava, owner.public_key()).start();
    assert!(started.live().snapshot().is_empty());
    publish(&fava, &list(&owner, 1, &[bob.public_key()]).await);
    settled(&started, &[bob.public_key()]).await;

    started.stop();
    started.stop();
    publish(&fava, &list(&owner, 2, &[carol.public_key()]).await);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        *started.live().snapshot(),
        BTreeSet::from([bob.public_key()])
    );
}

#[tokio::test]
async fn a_combination_runs_both_queries_and_combines_their_sets() {
    let fava = quiet();
    let (one, two, a, b, c) = (
        TestAccount::new("lq-1"),
        TestAccount::new("lq-2"),
        TestAccount::new("lq-ka"),
        TestAccount::new("lq-kb"),
        TestAccount::new("lq-kc"),
    );
    publish(
        &fava,
        &list(&one, 1, &[a.public_key(), b.public_key()]).await,
    );
    publish(
        &fava,
        &list(&two, 1, &[b.public_key(), c.public_key()]).await,
    );
    let (first, second) = (
        named_by(&fava, one.public_key()),
        named_by(&fava, two.public_key()),
    );
    let union = first.clone().combine(second.clone(), |x, y| x | y).start();
    let difference = first.clone().combine(second.clone(), |x, y| x - y).start();
    let intersection = first.combine(second, |x, y| x & y).start();
    settled(&union, &[a.public_key(), b.public_key(), c.public_key()]).await;
    settled(&difference, &[a.public_key()]).await;
    settled(&intersection, &[b.public_key()]).await;

    // A combination goes into a field like any query.
    let held = Held::default();
    let _notes = fava
        .subscribe(
            Filter::new().kinds(Kind::TEXT_NOTE).authors(
                named_by(&fava, one.public_key())
                    .combine(named_by(&fava, two.public_key()), |x, y| x - y),
            ),
        )
        .use_relays(false)
        .on_change(held.on_change())
        .start();
    let (from_a, from_b) = (note(&a, 1).await, note(&b, 2).await);
    publish(&fava, &from_a);
    publish(&fava, &from_b);
    held.is(&[&from_a]).await;
}

#[tokio::test]
async fn nested_queries_run_under_the_outers_relay_settings_unless_they_chain_their_own() {
    let fava = quiet();
    let owner = TestAccount::new("lq-ia").public_key();
    let (outer_relay, own_relay) = (relay("outer"), relay("own"));
    let nested_relays = |subscription: &Subscription| -> Vec<RelayUrl> {
        subscription
            .owner
            .nested
            .subscriptions()
            .iter()
            .flat_map(|nested| nested.requests().snapshot().to_vec())
            .map(|request| request.relay.url().clone())
            .collect()
    };
    let list_query = || {
        fava.subscribe(Filter::new().kinds(Kind::from(LIST)).authors(owner))
            .flat_map(keys)
    };
    let notes = |query: LiveQuery<PublicKey>| {
        fava.subscribe(Filter::new().kinds(Kind::TEXT_NOTE).authors(query))
    };

    let inherited = notes(list_query())
        .only_on_relays([outer_relay.clone()])
        .start();
    assert_eq!(nested_relays(&inherited), vec![outer_relay.clone()]);

    let own = notes(list_query().only_on_relays([own_relay.clone()]))
        .only_on_relays([outer_relay.clone()])
        .start();
    assert_eq!(nested_relays(&own), vec![own_relay.clone()]);

    // A setting chained on the builder before `flat_map` is the query's own; a later one on the
    // query replaces it.
    let on_builder = fava
        .subscribe(Filter::new().kinds(Kind::from(LIST)).authors(owner))
        .only_on_relays([own_relay.clone()])
        .flat_map(keys);
    let from_builder = notes(on_builder.clone())
        .only_on_relays([outer_relay.clone()])
        .start();
    assert_eq!(nested_relays(&from_builder), vec![own_relay.clone()]);
    let replaced = notes(on_builder.only_on_relays([outer_relay.clone()]))
        .only_on_relays([own_relay.clone()])
        .start();
    assert_eq!(nested_relays(&replaced), vec![outer_relay.clone()]);

    // `use_relays(false)` is inherited too.
    let silent = notes(list_query())
        .only_on_relays([outer_relay])
        .use_relays(false)
        .start();
    assert!(nested_relays(&silent).is_empty());
}

#[tokio::test]
async fn a_combination_with_its_own_settings_runs_its_parts_under_them() {
    let fava = quiet();
    let owner = TestAccount::new("lq-ca").public_key();
    let (outer, part, combined) = (relay("outer"), relay("part"), relay("combined"));
    let query = |relay: Option<&RelayUrl>| {
        let query = fava
            .subscribe(Filter::new().kinds(Kind::from(LIST)).authors(owner))
            .flat_map(keys);
        match relay {
            Some(relay) => query.only_on_relays([relay.clone()]),
            None => query,
        }
    };
    let combination = query(Some(&part))
        .combine(query(None), |x, y| x | y)
        .only_on_relays([combined.clone()]);
    let started = combination.start();
    let mut relays: Vec<RelayUrl> = started
        .requests()
        .snapshot()
        .iter()
        .map(|request| request.relay.url().clone())
        .collect();
    relays.sort();
    let mut expected = vec![part, combined];
    expected.sort();
    // The first part asks its own relay, the second the combination's; the operation's `outer`
    // reaches neither.
    assert_eq!(relays, expected);
    assert!(!relays.contains(&outer));
}

#[tokio::test]
async fn an_operation_starts_a_query_once_however_many_fields_hold_it() {
    let fava = quiet();
    let owner = TestAccount::new("lq-oa").public_key();
    let shared = named_by(&fava, owner);
    let filter = Filter::new()
        .kinds(Kind::TEXT_NOTE)
        .authors(shared.clone())
        .pubkeys(shared.clone());
    let both = fava.subscribe(&filter).start();
    assert_eq!(both.owner.nested.subscriptions().len(), 1);

    // A part of a combination that is also in another field is the same query.
    let other = named_by(&fava, owner);
    let combined = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::TEXT_NOTE)
                .authors(shared.clone().combine(other.clone(), |x, y| x | y))
                .pubkeys(other),
        )
        .start();
    assert_eq!(combined.owner.nested.subscriptions().len(), 2);
}

#[tokio::test]
async fn close_and_stop_reach_every_nested_query_and_one_started_later() {
    let fava = quiet();
    let owner = TestAccount::new("lq-xa");
    let relay = relay("relay");
    let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(
        fava.subscribe(
            Filter::new()
                .kinds(Kind::from(LIST))
                .authors(owner.public_key()),
        )
        .flat_map(keys),
    );
    let outer = fava
        .subscribe(&filter)
        .only_on_relays([relay.clone()])
        .start();
    let nested = outer.owner.nested.subscriptions();
    assert_eq!(nested[0].requests().snapshot().len(), 1);

    outer.close();
    assert!(nested[0].requests().snapshot().is_empty());

    // A field rebound after close starts its query already closed.
    let later = fava
        .subscribe(
            Filter::new()
                .kinds(Kind::from(LIST))
                .authors(owner.public_key()),
        )
        .flat_map(keys);
    filter.pubkeys(later);
    wait_until(|| outer.owner.nested.subscriptions().len() == 2).await;
    for subscription in outer.owner.nested.subscriptions() {
        assert!(subscription.requests().snapshot().is_empty());
    }

    // After stop the nested queries read nothing more.
    let watched = outer.owner.nested.subscriptions().remove(0);
    outer.stop();
    assert!(watched.requests().snapshot().is_empty());
}

#[tokio::test]
async fn a_query_reads_a_nested_field_once_without_relay_work() {
    let fava = quiet();
    let (owner, bob, carol) = (
        TestAccount::new("lq-qa"),
        TestAccount::new("lq-qb"),
        TestAccount::new("lq-qc"),
    );
    publish(&fava, &list(&owner, 1, &[bob.public_key()]).await);
    let (from_bob, from_carol) = (note(&bob, 1).await, note(&carol, 2).await);
    publish(&fava, &from_bob);
    publish(&fava, &from_carol);
    // Publishing reaches the cache through the event worker; the read waits for all three.
    wait_until(|| {
        fava.query(Filter::new().kinds([Kind::TEXT_NOTE, Kind::from(LIST)]))
            .get()
            .len()
            == 3
    })
    .await;
    let found = fava
        .query(
            Filter::new()
                .kinds(Kind::TEXT_NOTE)
                .authors(named_by(&fava, owner.public_key())),
        )
        .get();
    assert_eq!(
        found.iter().map(|event| event.id).collect::<Vec<_>>(),
        vec![from_bob.id]
    );
}

#[tokio::test]
async fn rebinding_a_field_to_a_plain_value_stops_the_query_it_held() {
    let fava = quiet();
    let owner = TestAccount::new("lq-ra").public_key();
    let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(
        fava.subscribe(Filter::new().kinds(Kind::from(LIST)).authors(owner))
            .flat_map(keys),
    );
    let outer = fava
        .subscribe(&filter)
        .only_on_relays([relay("outer")])
        .start();
    let nested = outer.owner.nested.subscriptions();
    assert_eq!(nested.len(), 1);
    assert_eq!(nested[0].requests().snapshot().len(), 1);

    filter.authors([owner]);
    wait_until(|| nested[0].requests().snapshot().is_empty()).await;
}

#[tokio::test]
async fn rebinding_away_from_a_combination_with_settings_stops_its_parts() {
    let fava = quiet();
    let owner = TestAccount::new("lq-rb").public_key();
    let part = || {
        fava.subscribe(Filter::new().kinds(Kind::from(LIST)).authors(owner))
            .flat_map(keys)
    };
    let filter = Filter::new().kinds(Kind::TEXT_NOTE).authors(
        part()
            .combine(part(), |x, y| x | y)
            .only_on_relays([relay("combined")]),
    );
    let outer = fava
        .subscribe(&filter)
        .only_on_relays([relay("outer")])
        .start();
    let before = outer.owner.nested.subscriptions();
    assert_eq!(before.len(), 2);

    filter.authors([owner]);
    wait_until(|| {
        before
            .iter()
            .all(|subscription| subscription.requests().snapshot().is_empty())
    })
    .await;
    // The combination's key space is forgotten, not kept listing stopped parts.
    assert!(outer.owner.nested.subscriptions().is_empty());
}
