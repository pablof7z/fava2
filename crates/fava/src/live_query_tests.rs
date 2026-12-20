//! Nested queries over a list that is not kind 3: kind 10000, whose `p` rows name the authors a
//! note query reads.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_builder::EventBuilder;
use fava_primitives::{
    Event, EventId, KIND_TEXT_NOTE, PublicKey, RelayUrl, Tag, Timestamp, public_keys,
};
use fava_test_support::TestAccount;

use crate::live_query::{Config, NestedQueries};
use crate::*;

const LIST: u16 = 10000;

fn quiet() -> Fava {
    crate::tests::quiet_fava()
}

fn relay(name: &str) -> RelayUrl {
    RelayUrl::parse(&format!("wss://{name}.example")).unwrap()
}

async fn list(author: &TestAccount, at: u64, named: &[PublicKey]) -> Arc<Event> {
    let event = EventBuilder::new()
        .kind(LIST)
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
    fava.subscribe(Filter::new().kinds(LIST).authors(authors))
        .use_relays(false)
        .flat_map(public_keys)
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
    fava.publish(Arc::clone(event))
        .only_on_relays([RelayUrl::parse("wss://target.example").unwrap()])
        .start()
        .unwrap();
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
                .kinds(KIND_TEXT_NOTE)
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
                .kinds(KIND_TEXT_NOTE)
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
async fn a_field_list_unions_and_without_and_intersect_combine_two_queries() {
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
    let difference = first.clone().without(second.clone()).start();
    let intersection = first.clone().intersect(second.clone()).start();
    settled(&difference, &[a.public_key()]).await;
    settled(&intersection, &[b.public_key()]).await;

    // A query goes into a field like any other part; a list of queries is their union.
    let (union, minus) = (Held::default(), Held::default());
    let _union = fava
        .subscribe(
            Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors([first.clone(), second.clone()]),
        )
        .use_relays(false)
        .on_change(union.on_change())
        .start();
    let _minus = fava
        .subscribe(
            Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors(first.without(second)),
        )
        .use_relays(false)
        .on_change(minus.on_change())
        .start();
    let (from_a, from_b, from_c) = (note(&a, 1).await, note(&b, 2).await, note(&c, 3).await);
    publish(&fava, &from_a);
    publish(&fava, &from_b);
    publish(&fava, &from_c);
    union.is(&[&from_a, &from_b, &from_c]).await;
    minus.is(&[&from_a]).await;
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
        fava.subscribe(Filter::new().kinds(LIST).authors(owner))
            .flat_map(public_keys)
    };
    let notes = |query: LiveQuery<PublicKey>| {
        fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(query))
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
        .subscribe(Filter::new().kinds(LIST).authors(owner))
        .only_on_relays([own_relay.clone()])
        .flat_map(public_keys);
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
async fn a_without_with_its_own_settings_runs_its_parts_under_them() {
    let fava = quiet();
    let owner = TestAccount::new("lq-ca").public_key();
    let (outer, part, combined) = (relay("outer"), relay("part"), relay("combined"));
    let query = |relay: Option<&RelayUrl>| {
        let query = fava
            .subscribe(Filter::new().kinds(LIST).authors(owner))
            .flat_map(public_keys);
        match relay {
            Some(relay) => query.only_on_relays([relay.clone()]),
            None => query,
        }
    };
    let difference = query(Some(&part))
        .without(query(None))
        .only_on_relays([combined.clone()]);
    let started = difference.start();
    let mut relays: Vec<RelayUrl> = started
        .requests()
        .snapshot()
        .iter()
        .map(|request| request.relay.url().clone())
        .collect();
    relays.sort();
    let mut expected = vec![part, combined];
    expected.sort();
    // The first part asks its own relay, the second the difference's; the operation's `outer`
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
        .kinds(KIND_TEXT_NOTE)
        .authors(shared.clone())
        .pubkeys(shared.clone());
    let both = fava.subscribe(&filter).start();
    assert_eq!(both.owner.nested.subscriptions().len(), 1);

    // A part of a list that is also in another field is the same query.
    let other = named_by(&fava, owner);
    let combined = fava
        .subscribe(
            Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors([shared.clone(), other.clone()])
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
    let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(
        fava.subscribe(Filter::new().kinds(LIST).authors(owner.public_key()))
            .flat_map(public_keys),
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
        .subscribe(Filter::new().kinds(LIST).authors(owner.public_key()))
        .flat_map(public_keys);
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
        fava.query(Filter::new().kinds([KIND_TEXT_NOTE, LIST]))
            .get()
            .unwrap()
            .len()
            == 3
    })
    .await;
    let found = fava
        .query(
            Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors(named_by(&fava, owner.public_key())),
        )
        .get()
        .unwrap();
    assert_eq!(
        found.iter().map(|event| event.id).collect::<Vec<_>>(),
        vec![from_bob.id]
    );
}

#[tokio::test]
async fn rebinding_a_field_to_a_plain_value_stops_the_query_it_held() {
    let fava = quiet();
    let owner = TestAccount::new("lq-ra").public_key();
    let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(
        fava.subscribe(Filter::new().kinds(LIST).authors(owner))
            .flat_map(public_keys),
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
async fn rebinding_away_from_a_without_with_settings_stops_its_parts() {
    let fava = quiet();
    let owner = TestAccount::new("lq-rb").public_key();
    let part = || {
        fava.subscribe(Filter::new().kinds(LIST).authors(owner))
            .flat_map(public_keys)
    };
    let filter = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(part().without(part()).only_on_relays([relay("combined")]));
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
    // The `without`'s key space is forgotten, not kept listing stopped parts.
    assert!(outer.owner.nested.subscriptions().is_empty());
}

#[tokio::test]
async fn rebinding_a_field_away_from_a_retained_live_query_stops_it() {
    let fava = quiet();
    let owner = TestAccount::new("lq-retained").public_key();
    // Retain `follows` in a local variable so its global strong count stays > 0 after rebind.
    let follows = fava
        .subscribe(Filter::new().kinds(LIST).authors(owner))
        .flat_map(public_keys);
    let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(follows.clone());
    let outer = fava
        .subscribe(&filter)
        .only_on_relays([relay("outer")])
        .start();
    let before = outer.owner.nested.subscriptions();
    assert_eq!(before.len(), 1);

    filter.authors([owner]);
    wait_until(|| {
        before
            .iter()
            .all(|subscription| subscription.requests().snapshot().is_empty())
    })
    .await;
    assert!(outer.owner.nested.subscriptions().is_empty());
    // Keep `follows` alive past the assertions to prove per-operation lease cleanup works.
    drop(follows);
}

// No mixed instants: where two or more inputs that can change meet, the filters an operation
// reads are those of one account or of the other, never a mix.

const FOLLOWS: u16 = 10001;
const MUTES: u16 = LIST;

async fn list_of(author: &TestAccount, kind: u16, at: u64, named: &[PublicKey]) -> Arc<Event> {
    let event = EventBuilder::new()
        .kind(kind)
        .add_tags(named.iter().map(|key| Tag::public_key(*key)))
        .created_at(Timestamp::from_secs(at))
        .finalize(author.public_key())
        .unwrap();
    Arc::new(author.sign(event).await)
}

type Filters = Vec<fava_primitives::FilterSnapshot>;

/// Every distinct filter list an operation's fold gave, sampled at each step a test takes and at
/// each change a list query delivers.
#[derive(Clone, Default)]
struct Sampler {
    used: Arc<std::sync::OnceLock<fava_live::Live<Filters>>>,
    seen: Arc<Mutex<Vec<Filters>>>,
}
impl Sampler {
    fn sample(&self) {
        let Some(used) = self.used.get() else { return };
        let now = (*used.snapshot()).clone();
        let mut seen = self.seen.lock().unwrap();
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    fn on_change(&self) -> impl Fn(ObservationChange) + Send + Sync + 'static {
        let sampler = self.clone();
        move |_| sampler.sample()
    }
    /// A list query naming the keys of the lists of `kind`, sampled at each change it delivers.
    fn list(
        &self,
        fava: &Fava,
        kind: u16,
        authors: impl Values<PublicKey>,
    ) -> LiveQuery<PublicKey> {
        fava.subscribe(Filter::new().kinds(kind).authors(authors))
            .use_relays(false)
            .on_change(self.on_change())
            .flat_map(public_keys)
    }
    /// Reads `filter` as an operation does, and samples what it gives from now on.
    fn watch(&self, filter: &Filter) -> (fava_live::Live<Filters>, Arc<NestedQueries>) {
        let nested = NestedQueries::new(Config {
            settings: Settings {
                use_relays: Some(false),
                ..Settings::default()
            },
            skip_cache: false,
            local_only: true,
        });
        let used = crate::filter::fold(std::slice::from_ref(filter), &nested).used;
        assert!(self.used.set(used.clone()).is_ok());
        self.sample();
        (used, nested)
    }
    fn forget(&self) {
        self.seen.lock().unwrap().clear();
        self.sample();
    }
    /// Samples at every scheduler step until `used` reads `target`, then for a while longer.
    async fn until(&self, target: &Filters) {
        let reached = |sampler: &Self| {
            sampler.sample();
            sampler.seen.lock().unwrap().last() == Some(target)
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            while !reached(self) {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the filters did not reach the expected ones within 3 seconds");
        for _ in 0..50 {
            tokio::task::yield_now().await;
            self.sample();
        }
    }
    fn seen(&self) -> Vec<Filters> {
        self.seen.lock().unwrap().clone()
    }
}

/// What a filter reads as.
fn reads(filter: &Filter) -> Filters {
    vec![crate::filter::snapshot(filter)]
}

#[tokio::test(flavor = "current_thread")]
async fn a_switch_from_alice_to_bob_never_mixes_their_follows_mutes_and_feed() {
    let fava = quiet();
    let (alice, bob) = (TestAccount::new("gt-a"), TestAccount::new("gt-b"));
    let (x, y, shared) = (
        TestAccount::new("gt-x").public_key(),
        TestAccount::new("gt-y").public_key(),
        TestAccount::new("gt-s").public_key(),
    );
    // Alice follows x and the shared key and mutes the shared key; Bob follows y and the shared
    // key and mutes y. Mixed, Bob's follows minus Alice's mutes would show y; Alice's follows
    // minus Bob's mutes would show the shared key.
    publish(&fava, &list_of(&alice, FOLLOWS, 1, &[x, shared]).await);
    publish(&fava, &list_of(&alice, MUTES, 1, &[shared]).await);
    publish(&fava, &list_of(&bob, FOLLOWS, 1, &[y, shared]).await);
    publish(&fava, &list_of(&bob, MUTES, 1, &[y]).await);
    let sampler = Sampler::default();
    let me = fava.current_pubkey();
    let feed = Filter::new().kinds(KIND_TEXT_NOTE).authors(
        sampler
            .list(&fava, FOLLOWS, me.clone())
            .without(sampler.list(&fava, MUTES, me)),
    );
    let (_used, _nested) = sampler.watch(&feed);

    let state = |keys: &[PublicKey]| {
        reads(
            &Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors(keys.iter().copied().collect::<BTreeSet<_>>()),
        )
    };
    fava.log_in(alice.signer());
    sampler.until(&state(&[x])).await;
    sampler.forget();
    fava.log_in(bob.signer());
    sampler.until(&state(&[shared])).await;
    assert_eq!(sampler.seen(), vec![state(&[x]), state(&[shared])]);
    sampler.forget();
    fava.log_in(alice.signer());
    sampler.until(&state(&[x])).await;
    assert_eq!(sampler.seen(), vec![state(&[shared]), state(&[x])]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_switch_never_pairs_one_accounts_follows_with_the_others_p_tag() {
    let fava = quiet();
    let (alice, bob) = (TestAccount::new("gp-a"), TestAccount::new("gp-b"));
    let (x, y) = (
        TestAccount::new("gp-x").public_key(),
        TestAccount::new("gp-y").public_key(),
    );
    publish(&fava, &list_of(&alice, FOLLOWS, 1, &[x]).await);
    publish(&fava, &list_of(&bob, FOLLOWS, 1, &[y]).await);
    let sampler = Sampler::default();
    // Notes by the people I follow that mention me.
    let mentions = Filter::new()
        .kinds(KIND_TEXT_NOTE)
        .authors(sampler.list(&fava, FOLLOWS, fava.current_pubkey()))
        .pubkeys(fava.current_pubkey());
    let (_used, _nested) = sampler.watch(&mentions);

    let state = |follow: PublicKey, me: &TestAccount| {
        reads(
            &Filter::new()
                .kinds(KIND_TEXT_NOTE)
                .authors(follow)
                .pubkeys(me.public_key()),
        )
    };
    fava.log_in(alice.signer());
    sampler.until(&state(x, &alice)).await;
    sampler.forget();
    fava.log_in(bob.signer());
    sampler.until(&state(y, &bob)).await;
    // Alice's follows with Bob's key, or Bob's follows with Alice's, are in neither result.
    assert_eq!(sampler.seen(), vec![state(x, &alice), state(y, &bob)]);
}

#[tokio::test(flavor = "current_thread")]
async fn a_switch_reads_bobs_follows_from_the_cache_or_starts_with_bob_alone() {
    let fava = quiet();
    let (alice, bob) = (TestAccount::new("gc-a"), TestAccount::new("gc-b"));
    let (x, y) = (
        TestAccount::new("gc-x").public_key(),
        TestAccount::new("gc-y").public_key(),
    );
    publish(&fava, &list_of(&alice, FOLLOWS, 1, &[x]).await);
    let sampler = Sampler::default();
    // The mute lists of me and of the people I follow.
    let me = fava.current_pubkey();
    let mutes = Filter::new()
        .kinds(MUTES)
        .authors((me.clone(), sampler.list(&fava, FOLLOWS, me)));
    let (_used, _nested) = sampler.watch(&mutes);
    let state = |keys: &[PublicKey]| {
        reads(
            &Filter::new()
                .kinds(MUTES)
                .authors(keys.iter().copied().collect::<BTreeSet<_>>()),
        )
    };
    let (a, b) = (alice.public_key(), bob.public_key());
    fava.log_in(alice.signer());
    sampler.until(&state(&[a, x])).await;

    // Bob's kind 3 is not in the cache: the mutes ask for Bob alone, never Bob and x.
    sampler.forget();
    fava.log_in(bob.signer());
    sampler.until(&state(&[b])).await;
    assert_eq!(sampler.seen(), vec![state(&[a, x]), state(&[b])]);

    // It arrives: the follows' mute lists join.
    sampler.forget();
    publish(&fava, &list_of(&bob, FOLLOWS, 2, &[y]).await);
    sampler.until(&state(&[b, y])).await;
    assert_eq!(sampler.seen(), vec![state(&[b]), state(&[b, y])]);

    // Bob's kind 3 is cached now: each switch goes straight from one whole state to the other.
    sampler.forget();
    fava.log_in(alice.signer());
    sampler.until(&state(&[a, x])).await;
    assert_eq!(sampler.seen(), vec![state(&[b, y]), state(&[a, x])]);
    sampler.forget();
    fava.log_in(bob.signer());
    sampler.until(&state(&[b, y])).await;
    assert_eq!(sampler.seen(), vec![state(&[a, x]), state(&[b, y])]);
}

/// A query whose set and currency the test moves by hand.
struct Hand {
    values: fava_live::Value<BTreeSet<PublicKey>>,
    current: fava_live::Value<bool>,
}
impl Hand {
    fn new() -> Self {
        Self {
            values: fava_live::Value::new(BTreeSet::new()),
            current: fava_live::Value::new(true),
        }
    }
    fn query(&self) -> LiveQuery<PublicKey> {
        let (values, current) = (self.values.live(), self.current.live());
        LiveQuery::new(Config::default(), move |_, _, _| {
            crate::live_query::Started {
                piece: crate::meet::Piece {
                    values: values.clone(),
                    current: current.clone(),
                    seen: None,
                    witnesses: None,
                    bindings: Arc::new(crate::live_query::Bindings::default()),
                    query: None,
                },
                subscriptions: Vec::new(),
                child: None,
            }
        })
    }
    fn move_to(&self, keys: &[PublicKey], current: bool) {
        self.values.set(keys.iter().copied().collect()).unwrap();
        self.current.set(current).unwrap();
    }
}

/// The authors the operation reads for `filter`.
fn authors_of(used: &fava_live::Live<Filters>) -> Option<BTreeSet<PublicKey>> {
    used.snapshot()[0].authors.clone()
}

fn keys_of(names: &[&str]) -> Vec<PublicKey> {
    names
        .iter()
        .map(|name| TestAccount::new(name).public_key())
        .collect()
}

#[test]
fn a_filter_with_one_changing_query_follows_it_while_it_is_not_current() {
    let k = keys_of(&["h1-a", "h1-b"]);
    let inner = Hand::new();
    let filter = Filter::new().authors(inner.query());
    let nested = NestedQueries::new(Config::default());
    let used = crate::filter::fold(std::slice::from_ref(&filter), &nested).used;
    inner.move_to(&[k[0]], false);
    assert_eq!(authors_of(&used), Some(BTreeSet::from([k[0]])));
    inner.move_to(&[k[1]], false);
    assert_eq!(authors_of(&used), Some(BTreeSet::from([k[1]])));
}

#[test]
fn one_query_held_in_two_places_is_one_changing_input() {
    let k = keys_of(&["h2-a", "h2-b"]);
    for filter in [
        |q: LiveQuery<PublicKey>| Filter::new().authors([q.clone(), q]),
        |q: LiveQuery<PublicKey>| Filter::new().authors(q.clone()).pubkeys(q),
    ] {
        let inner = Hand::new();
        let filter = filter(inner.query());
        let nested = NestedQueries::new(Config::default());
        let used = crate::filter::fold(std::slice::from_ref(&filter), &nested).used;
        // A hold keeps the last value read, so read one first.
        assert_eq!(authors_of(&used), Some(BTreeSet::new()));
        inner.move_to(&[k[0]], false);
        assert_eq!(authors_of(&used), Some(BTreeSet::from([k[0]])));
    }
}

#[test]
fn two_changing_queries_hold_until_both_are_current() {
    let k = keys_of(&["h3-a", "h3-b"]);
    let (first, second) = (Hand::new(), Hand::new());
    let filter = Filter::new().authors((first.query(), second.query()));
    let nested = NestedQueries::new(Config::default());
    let used = crate::filter::fold(std::slice::from_ref(&filter), &nested).used;
    assert_eq!(authors_of(&used), Some(BTreeSet::new()));
    first.move_to(&[k[0]], true);
    second.move_to(&[], false);
    assert_eq!(authors_of(&used), Some(BTreeSet::new()));
    second.move_to(&[k[1]], true);
    assert_eq!(authors_of(&used), Some(BTreeSet::from([k[0], k[1]])));
}
