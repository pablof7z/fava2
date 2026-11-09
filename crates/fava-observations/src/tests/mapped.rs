use super::support::Source;
use crate::*;
use fava_event_builder::{Draft, EventBuilder};
use fava_event_model::EventWithRelays;
use fava_primitives::{Event, Tag, Timestamp};
use fava_test_support::TestAccount;

/// The `t` tag values of an event: a list-shaped mapping that depends on no kind.
fn hashtags(event: &Event) -> Vec<String> {
    event
        .tags
        .iter()
        .filter(|tag| tag.as_slice().first().is_some_and(|name| name == "t"))
        .filter_map(|tag| tag.as_slice().get(1).cloned())
        .collect()
}

async fn tagged(keys: &TestAccount, kind: u16, at: u64, tags: &[&str]) -> EventWithRelays {
    let mut builder = EventBuilder::new()
        .kind(kind)
        .created_at(Timestamp::from_secs(at));
    for tag in tags {
        builder = builder.tag(Tag::parse(["t", tag]).unwrap());
    }
    let event = keys
        .sign(builder.finalize(keys.public_key()).unwrap())
        .await;
    EventWithRelays {
        event: Arc::new(event),
        relays: BTreeSet::new(),
    }
}

fn set(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

fn mapped_over(source: &Source, kind: u16) -> (Observation, Live<BTreeSet<String>>) {
    let Mapped {
        on_change, values, ..
    } = mapped(hashtags);
    let observation = source.views.0.observe(
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        None,
        true,
        on_change,
    );
    (observation, values)
}

fn mapped_seen(source: &Source, kind: u16) -> (Observation, Live<BTreeMap<String, Seen>>) {
    let Mapped {
        on_change, seen, ..
    } = mapped(hashtags);
    let observation = source.views.0.observe(
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        None,
        true,
        on_change,
    );
    (observation, seen)
}

fn seen_of(events: usize, newest: u64, oldest: u64) -> Seen {
    Seen {
        events,
        newest: Timestamp::from_secs(newest),
        oldest: Timestamp::from_secs(oldest),
    }
}

fn names(list: &[(String, Seen)]) -> Vec<&str> {
    list.iter().map(|(value, _)| value.as_str()).collect()
}

#[tokio::test]
async fn the_set_is_the_union_of_the_selected_events_values_and_a_removed_event_takes_its_own() {
    let source = Source::new();
    let (alice, bob) = (TestAccount::new("m1a"), TestAccount::new("m1b"));
    let (_observation, values) = mapped_over(&source, 10000);
    assert!(values.snapshot().is_empty());
    let first = tagged(&alice, 10000, 1, &["x", "y"]).await;
    let second = tagged(&bob, 10000, 2, &["y", "z"]).await;
    source.put(first.clone());
    source.put(second);
    assert_eq!(*values.snapshot(), set(&["x", "y", "z"]));
    // "y" stays while one selected event still gives it.
    source.remove(first.id());
    assert_eq!(*values.snapshot(), set(&["y", "z"]));
}

#[tokio::test]
async fn a_replacement_swaps_the_old_lists_values_for_the_new_lists_in_one_write() {
    let source = Source::new();
    let alice = TestAccount::new("m2a");
    let (_observation, values) = mapped_over(&source, 10000);
    source.put(tagged(&alice, 10000, 1, &["x", "y"]).await);
    assert_eq!(*values.snapshot(), set(&["x", "y"]));
    let mut changes = values.changes();
    source.put(tagged(&alice, 10000, 2, &["y", "z"]).await);
    changes.changed().await.unwrap();
    assert_eq!(*values.snapshot(), set(&["y", "z"]));
}

#[tokio::test]
async fn a_replacement_with_the_same_values_wakes_nobody() {
    let source = Source::new();
    let alice = TestAccount::new("m3a");
    let (_observation, values) = mapped_over(&source, 10000);
    source.put(tagged(&alice, 10000, 1, &["x"]).await);
    let revision = values.revision();
    source.put(tagged(&alice, 10000, 2, &["x"]).await);
    assert_eq!(values.revision(), revision);
    assert_eq!(*values.snapshot(), set(&["x"]));
}

#[tokio::test]
async fn seen_counts_events_once_each_and_keeps_the_newest_and_oldest_times() {
    let source = Source::new();
    let (alice, bob) = (TestAccount::new("s1a"), TestAccount::new("s1b"));
    let (_observation, seen) = mapped_seen(&source, 10001);
    // Alice names "n" twice in one event: it counts once.
    source.put(tagged(&alice, 10001, 10, &["n", "n", "m"]).await);
    source.put(tagged(&bob, 10001, 30, &["n"]).await);
    let seen = seen.snapshot();
    assert_eq!(seen["n"], seen_of(2, 30, 10));
    assert_eq!(seen["m"], seen_of(1, 10, 10));
}

#[tokio::test]
async fn removing_a_naming_event_changes_the_numbers_and_the_order() {
    let source = Source::new();
    let (alice, bob, carol) = (
        TestAccount::new("s2a"),
        TestAccount::new("s2b"),
        TestAccount::new("s2c"),
    );
    let (_observation, seen) = mapped_seen(&source, 10001);
    source.put(tagged(&alice, 10001, 10, &["n"]).await);
    let bobs = tagged(&bob, 10001, 30, &["n"]).await;
    source.put(bobs.clone());
    source.put(tagged(&carol, 10001, 20, &["m"]).await);

    let held = seen.snapshot();
    assert_eq!(names(&By::Count.order(&held)), ["n", "m"]);
    assert_eq!(names(&By::Newest.order(&held)), ["n", "m"]);
    assert_eq!(names(&By::Oldest.order(&held)), ["n", "m"]);

    source.remove(bobs.id());
    let held = seen.snapshot();
    assert_eq!(held["n"], seen_of(1, 10, 10));
    // Counts tie, so the value's own order decides: "m" before "n".
    assert_eq!(names(&By::Count.order(&held)), ["m", "n"]);
    assert_eq!(names(&By::Newest.order(&held)), ["m", "n"]);
    assert_eq!(names(&By::Oldest.order(&held)), ["n", "m"]);
}

#[tokio::test]
async fn a_replacement_with_the_same_values_moves_seen_but_not_the_set() {
    let source = Source::new();
    let alice = TestAccount::new("s3a");
    let Mapped {
        on_change,
        values,
        seen,
        ..
    } = mapped(hashtags);
    let _observation = source.views.0.observe(
        Live::fixed(vec![FilterSnapshot::new().kind(10002)]),
        None,
        true,
        on_change,
    );
    source.put(tagged(&alice, 10002, 1, &["x"]).await);
    let (values_revision, seen_revision) = (values.revision(), seen.revision());
    source.put(tagged(&alice, 10002, 5, &["x"]).await);
    assert_eq!(values.revision(), values_revision);
    assert_ne!(seen.revision(), seen_revision);
    assert_eq!(seen.snapshot()["x"], seen_of(1, 5, 5));
}
