use super::support::Source;
use crate::*;
use fava_event_builder::{Draft, EventBuilder};
use fava_event_model::EventWithRelays;
use fava_primitives::{Event, Kind, Tag, Timestamp};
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

async fn tagged(keys: &TestAccount, kind: Kind, at: u64, tags: &[&str]) -> EventWithRelays {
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

fn mapped_over(source: &Source, kind: Kind) -> (Observation, Live<BTreeSet<String>>) {
    let (on_change, values) = mapped(hashtags);
    let observation = source.views.0.observe(
        Live::fixed(vec![FilterSnapshot::new().kind(kind)]),
        None,
        true,
        on_change,
    );
    (observation, values)
}

#[tokio::test]
async fn the_set_is_the_union_of_the_selected_events_values_and_a_removed_event_takes_its_own() {
    let source = Source::new();
    let (alice, bob) = (TestAccount::new("m1a"), TestAccount::new("m1b"));
    let (_observation, values) = mapped_over(&source, Kind::from(10000));
    assert!(values.snapshot().is_empty());
    let first = tagged(&alice, Kind::from(10000), 1, &["x", "y"]).await;
    let second = tagged(&bob, Kind::from(10000), 2, &["y", "z"]).await;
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
    let (_observation, values) = mapped_over(&source, Kind::from(10000));
    source.put(tagged(&alice, Kind::from(10000), 1, &["x", "y"]).await);
    assert_eq!(*values.snapshot(), set(&["x", "y"]));
    let mut changes = values.changes();
    source.put(tagged(&alice, Kind::from(10000), 2, &["y", "z"]).await);
    changes.changed().await.unwrap();
    assert_eq!(*values.snapshot(), set(&["y", "z"]));
}

#[tokio::test]
async fn a_replacement_with_the_same_values_wakes_nobody() {
    let source = Source::new();
    let alice = TestAccount::new("m3a");
    let (_observation, values) = mapped_over(&source, Kind::from(10000));
    source.put(tagged(&alice, Kind::from(10000), 1, &["x"]).await);
    let revision = values.revision();
    source.put(tagged(&alice, Kind::from(10000), 2, &["x"]).await);
    assert_eq!(values.revision(), revision);
    assert_eq!(*values.snapshot(), set(&["x"]));
}
