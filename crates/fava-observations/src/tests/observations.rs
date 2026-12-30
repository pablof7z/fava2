use super::support::{
    AsInput, CollectedObservation, Source, TestCache, observations, observed, read,
};
use crate::*;
use fava_event_builder::EventBuilder;
use fava_event_model::{CoordinateState, DeletionTarget, EventWithRelays};
use fava_event_store::{CacheError, EventCache};
use fava_primitives::{
    Coordinate, Event, KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE, PublicKey, Tag,
    Timestamp,
};
use fava_test_support::TestAccount;
use std::sync::mpsc;

fn wrap(event: Event) -> EventWithRelays {
    EventWithRelays {
        event: Arc::new(event),
        relays: BTreeSet::new(),
    }
}
fn shown_by(event: &Arc<Event>, relay: &RelayUrl) -> EventWithRelays {
    EventWithRelays {
        event: Arc::clone(event),
        relays: BTreeSet::from([relay.clone()]),
    }
}
async fn record(keys: &TestAccount, kind: u16, at: u64, tag: Option<&str>) -> EventWithRelays {
    let mut builder = EventBuilder::new()
        .kind(kind)
        .set_content(at.to_string())
        .created_at(Timestamp::from_secs(at));
    if let Some(tag) = tag {
        builder = builder.tag(Tag::parse(["t", tag]).unwrap());
    }
    wrap(
        keys.sign(builder.finalize(keys.public_key()).unwrap())
            .await,
    )
}
fn change(record: &EventWithRelays) -> EventChange {
    EventChange {
        event: Some(record.clone()),
        ..Default::default()
    }
}
async fn deletion_of(author: &TestAccount, target: EventId, at: u64) -> EventWithRelays {
    let deletion = EventBuilder::new()
        .kind(KIND_EVENT_DELETION)
        .tag(Tag::event(target))
        .created_at(Timestamp::from_secs(at))
        .finalize(author.public_key())
        .unwrap();
    wrap(author.sign(deletion).await)
}
fn ids(observation: &CollectedObservation) -> Vec<EventId> {
    observation
        .events()
        .snapshot()
        .iter()
        .map(|event| event.id)
        .collect()
}

#[tokio::test]
async fn intended_relay_changes_admit_existing_and_new_views_and_retract_only_unconfirmed_membership()
 {
    let source = Source::new();
    let event = record(&TestAccount::new("intent"), KIND_TEXT_NOTE, 1, None).await;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let filter = FilterSnapshot::new().id(event.id());
    let first = source
        .views
        .observe(filter.clone(), Some([a.clone()].into()));
    let second = source
        .views
        .observe(filter.clone(), Some([b.clone()].into()));
    source.put(event.clone());
    assert!(ids(&first).is_empty());
    source.intend(event.id(), [a.clone()].into());
    assert_eq!(ids(&first), vec![event.id()]);
    assert!(ids(&second).is_empty());
    let later = source.views.observe(filter, Some([a.clone()].into()));
    assert_eq!(ids(&later), vec![event.id()]);
    source.intend(event.id(), [a.clone(), b.clone()].into());
    assert_eq!(ids(&second), vec![event.id()]);
    source.put(shown_by(&event.event, &a));
    source.evict();
    source.intend(event.id(), BTreeSet::new());
    assert_eq!(ids(&first), vec![event.id()]);
    assert_eq!(ids(&later), vec![event.id()]);
    assert!(ids(&second).is_empty());
    // Regaining an intention routes the event again after its old membership was removed.
    source.intend(event.id(), [b].into());
    assert_eq!(ids(&second), vec![event.id()]);
}

#[tokio::test]
async fn ephemeral_confirmation_survives_an_ended_intention() {
    let source = Source::new();
    let event = record(&TestAccount::new("ephemeral-intent"), 20_001, 1, None).await;
    let relay = RelayUrl::parse("wss://ephemeral.example").unwrap();
    let view = source.views.observe(
        FilterSnapshot::new().id(event.id()),
        Some([relay.clone()].into()),
    );
    source.put(event.clone());
    source.intend(event.id(), [relay.clone()].into());
    assert_eq!(ids(&view), vec![event.id()]);
    source.put(shown_by(&event.event, &relay));
    source.intend(event.id(), BTreeSet::new());
    assert_eq!(ids(&view), vec![event.id()]);
}

#[tokio::test]
async fn an_intention_update_cannot_reintroduce_a_deleted_event_retained_by_its_publisher() {
    let source = Source::new();
    let author = TestAccount::new("deleted-intent");
    let event = record(&author, KIND_TEXT_NOTE, 1, None).await;
    let relay = RelayUrl::parse("wss://deleted.example").unwrap();
    let view = source.views.observe(
        FilterSnapshot::new().id(event.id()),
        Some([relay.clone()].into()),
    );
    source.put(event.clone());
    source.intend(event.id(), [relay.clone()].into());
    assert_eq!(ids(&view), vec![event.id()]);
    source.put(deletion_of(&author, event.id(), 2).await);
    assert!(ids(&view).is_empty());
    source.intend(event.id(), BTreeSet::new());
    source.intend(event.id(), [relay].into());
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn replacement_moves_tag_views_but_preserves_explicit_ids_per_filter() {
    let source = Source::new();
    let views = source.views.clone();
    let author = TestAccount::new("k1");
    let first = record(&author, 30000, 1, Some("rust")).await;
    source.put(first.clone());
    let rust = views.observe(FilterSnapshot::new().hashtag("rust"), None);
    let other = views.observe(FilterSnapshot::new().hashtag("not-rust"), None);
    let latest = views.observe(FilterSnapshot::new().kind(30000), None);
    let exact = views.observe(FilterSnapshot::new().id(first.id()), None);
    let mixed_filters = vec![
        FilterSnapshot::new().id(first.id()),
        FilterSnapshot::new().kind(30000),
    ];
    let mixed = views.observe(mixed_filters.clone(), None);
    let exact_revision = exact.events().capture().revision();
    let second = record(&author, 30000, 2, Some("not-rust")).await;
    source.put(second.clone());
    assert!(ids(&rust).is_empty());
    assert_eq!(ids(&other), vec![second.id()]);
    assert_eq!(ids(&latest), vec![second.id()]);
    assert_eq!(ids(&exact), vec![first.id()]);
    assert_eq!(exact.events().capture().revision(), exact_revision);
    assert_eq!(ids(&mixed), vec![second.id(), first.id()]);
    // Replaced versions are hard-deleted from storage, so a fresh cache read returns only `second`
    // while live exact-ID observations continue holding `first` in memory.
    assert_eq!(
        read(&views, &mixed_filters, None)
            .iter()
            .map(|event| event.id)
            .collect::<Vec<_>>(),
        vec![second.id()]
    );
    let third = record(&author, 30000, 3, None).await;
    source.put(third.clone());
    assert!(ids(&other).is_empty());
    assert_eq!(ids(&latest), vec![third.id()]);
    assert_eq!(ids(&exact), vec![first.id()]);
}

#[tokio::test]
async fn removal_keeps_limit_unfilled_and_unrelated_input_does_not_rebackfill() {
    let source = Source::new();
    let views = source.views.clone();
    let author = TestAccount::new("k2");
    let first = record(&author, KIND_TEXT_NOTE, 1, None).await;
    let second = record(&author, KIND_TEXT_NOTE, 2, None).await;
    source.put(first.clone());
    source.put(second.clone());
    let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1)];
    let view = views.observe(filters.clone(), None);
    assert_eq!(ids(&view), vec![second.id()]);
    let reads = source.reads();
    source.put(record(&author, KIND_METADATA, 3, None).await);
    assert_eq!(source.reads(), reads);
    source.remove(second.id());
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn without_backfill_nothing_stored_is_read_and_every_arrival_is_received_repeats_included() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k2s");
    let stored = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    source.store(stored.clone());
    let reads = source.reads();
    let view = views.observe_with(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None, false);
    assert!(ids(&view).is_empty());
    assert_eq!(source.reads(), reads);
    // A relay sends the event the cache already held.
    source.put(stored.clone());
    assert_eq!(ids(&view), vec![stored.id()]);
    let fresh = record(&keys, KIND_TEXT_NOTE, 2, None).await;
    source.put(fresh.clone());
    assert_eq!(ids(&view), vec![fresh.id(), stored.id()]);
}

#[tokio::test]
async fn without_backfill_a_filter_change_reads_nothing_and_drops_what_no_longer_matches() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k3s");
    let note = record(&keys, KIND_TEXT_NOTE, 1, Some("rust")).await;
    let other = record(&keys, KIND_TEXT_NOTE, 2, Some("go")).await;
    let profile = record(&keys, KIND_METADATA, 3, None).await;
    source.store(profile.clone());
    let filter = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let view = views.observe_with(&filter, None, false);
    source.put(note.clone());
    source.put(other.clone());
    assert_eq!(ids(&view), vec![other.id(), note.id()]);
    let reads = source.reads();
    let mut changed = view.events().changes();
    filter
        .set(vec![
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).hashtag("rust"),
        ])
        .unwrap();
    changed.changed().await.unwrap();
    assert_eq!(ids(&view), vec![note.id()]);
    // Widening finds nothing in storage: the stored note tagged "go" stays unseen.
    let mut refiltered = view.filters().changes();
    filter
        .set(vec![
            FilterSnapshot::new()
                .kind(KIND_TEXT_NOTE)
                .hashtags(["rust", "go"]),
        ])
        .unwrap();
    refiltered.changed().await.unwrap();
    assert_eq!(ids(&view), vec![note.id()]);
    assert_eq!(source.reads(), reads);
}

#[tokio::test]
async fn live_results_survive_eviction_until_removed_including_pinned_ids() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k3");
    let first = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    source.put(first.clone());
    let ordinary = views.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None);
    let pinned = views.observe(FilterSnapshot::new().id(first.id()), None);
    source.evict();
    let next = record(&keys, KIND_TEXT_NOTE, 2, None).await;
    source.put(next.clone());
    assert_eq!(ids(&ordinary), vec![next.id(), first.id()]);
    source.put(deletion_of(&keys, first.id(), 3).await);
    assert_eq!(ids(&ordinary), vec![next.id()]);
    assert!(ids(&pinned).is_empty());
}

#[tokio::test]
async fn backfill_is_the_caches_limited_then_admitted_answer_without_refilling() {
    let source = Source::new();
    let views = source.views.clone();
    let relay = RelayUrl::parse("wss://admitted.example").unwrap();
    let older = record(&TestAccount::new("k4"), KIND_TEXT_NOTE, 1, None).await;
    let older = shown_by(&older.event, &relay);
    let newer = record(&TestAccount::new("k5"), KIND_TEXT_NOTE, 2, None).await;
    source.store(older.clone());
    source.store(newer);
    let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1);
    let admitted = BTreeSet::from([relay]);
    let reads = source.reads();
    let observation = views.observe(filter, Some(admitted));
    // The cache limits and admits (observations A13). Whether the older event fits depends on
    // whether the cache has flushed both writes, so only the single read and the absence of the
    // unadmitted newer event are fixed: the backfill is never refilled.
    let held = ids(&observation);
    assert!(held.is_empty() || held == vec![older.id()]);
    assert_eq!(source.reads(), reads + 1);
}

#[tokio::test]
async fn relay_facts_and_unsigned_updates_use_normal_results() {
    let source = Source::new();
    let views = source.views.clone();
    let relay = RelayUrl::parse("wss://one.example").unwrap();
    let keys = TestAccount::new("k6");
    let signed = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let mut unsigned = (*signed.event).clone();
    unsigned.sig = None;
    // Stored directly: `FavaEvents` verifies an unsigned event a relay shows and drops it.
    source.store(shown_by(&Arc::new(unsigned), &relay));
    let view = views.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE),
        Some(BTreeSet::from([relay.clone()])),
    );
    assert_eq!(ids(&view), vec![signed.id()]);
    assert!(view.events().snapshot()[0].sig.is_none());
    source.put(shown_by(&signed.event, &relay));
    assert!(view.events().snapshot()[0].sig.is_some());
}

#[tokio::test]
async fn an_event_no_relay_has_shown_is_not_admitted_until_one_does() {
    let source = Source::new();
    let views = source.views.clone();
    let relay = RelayUrl::parse("wss://one.example").unwrap();
    let local = record(&TestAccount::new("k7"), KIND_TEXT_NOTE, 1, None).await;
    source.put(local.clone());
    let admitted = BTreeSet::from([relay.clone()]);
    let filter = FilterSnapshot::new().kind(KIND_TEXT_NOTE);
    let view = views.observe(filter.clone(), Some(admitted.clone()));
    assert!(ids(&view).is_empty());
    assert!(read(&views, &[filter], Some(&admitted)).is_empty());
    source.put(shown_by(&local.event, &relay));
    assert_eq!(ids(&view), vec![local.id()]);
}

#[tokio::test]
async fn live_filters_refilter_same_view_and_close_ends_signals() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k8");
    let note = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let profile = record(&keys, KIND_METADATA, 2, None).await;
    source.put(note.clone());
    source.put(profile.clone());
    let filter = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let view = views.observe(&filter, None);
    let mut changed = view.events().changes();
    filter
        .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
        .unwrap();
    changed.changed().await.unwrap();
    assert_eq!(ids(&view), vec![profile.id()]);
    view.close();
    assert!(changed.changed().await.is_err());
}

#[tokio::test]
async fn explicit_id_does_not_bypass_deletion() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k9");
    let event = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    source.put(event.clone());
    let view = views.observe(FilterSnapshot::new().id(event.id()), None);
    let deletion = EventBuilder::new()
        .kind(KIND_EVENT_DELETION)
        .tag(Tag::parse(["e", &event.id().to_hex()]).unwrap())
        .created_at(Timestamp::from_secs(2))
        .finalize(keys.public_key())
        .unwrap();
    let deletion = keys.sign(deletion).await;
    source.put(wrap(deletion));
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn resolved_deletion_reaches_evicted_holders_without_refill() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k10");
    let mut events = Vec::new();
    for at in 1..=21 {
        events.push(record(&alice, KIND_TEXT_NOTE, at, None).await);
    }
    for event in &events {
        source.put(event.clone());
    }
    let view = views.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(20), None);
    let target = events.last().unwrap();
    let exact = views.observe(FilterSnapshot::new().id(target.id()), None);
    assert_eq!(ids(&view).len(), 20);
    let reads = source.reads();
    source.evict();
    // The view applies the deletion fava-events resolved, never the tags: another author's
    // deletion of the same event removes nothing.
    source.put(deletion_of(&TestAccount::new("k11"), target.id(), 22).await);
    assert_eq!(ids(&view).len(), 20);
    assert_eq!(ids(&exact), vec![target.id()]);
    source.put(deletion_of(&alice, target.id(), 22).await);
    assert_eq!(ids(&view).len(), 19);
    assert!(ids(&exact).is_empty());
    assert_eq!(source.reads(), reads);
    source.put(record(&alice, KIND_TEXT_NOTE, 23, None).await);
    assert_eq!(ids(&view).len(), 20);
}

#[tokio::test]
async fn alternatives_are_indexed_once_and_residual_constraints_still_apply() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k12");
    let bob = TestAccount::new("k13");
    let filter = FilterSnapshot::new()
        .authors([alice.public_key(), bob.public_key()])
        .kinds([KIND_TEXT_NOTE, KIND_METADATA])
        .hashtags(["rust", "nostr"])
        .since(Timestamp::from_secs(10))
        .until(Timestamp::from_secs(20));
    let constrained = views.observe(filter, None);
    let tags = views.observe(FilterSnapshot::new().hashtags(["rust", "nostr"]), None);
    let event = EventBuilder::new()
        .kind(KIND_METADATA)
        .set_content("both tags")
        .add_tags([
            Tag::hashtag("nostr"),
            Tag::hashtag("rust"),
            Tag::hashtag("nostr"),
        ])
        .created_at(Timestamp::from_secs(20))
        .finalize(bob.public_key())
        .unwrap();
    let event = bob.sign(event).await;
    let event = wrap(event);
    source.put(event.clone());
    assert_eq!(ids(&constrained), vec![event.id()]);
    assert_eq!(ids(&tags), vec![event.id()]);
    let late = record(&bob, KIND_TEXT_NOTE, 21, Some("nostr")).await;
    source.put(late.clone());
    assert_eq!(ids(&constrained), vec![event.id()]);
    assert_eq!(ids(&tags), vec![late.id(), event.id()]);
}

#[tokio::test]
async fn backfill_limits_apply_independently_before_combining_filters() {
    let source = Source::new();
    let views = source.views.clone();
    let author = TestAccount::new("k14");
    let first = record(&author, KIND_TEXT_NOTE, 1, None).await;
    let second = record(&author, KIND_TEXT_NOTE, 2, None).await;
    let third = record(&author, KIND_TEXT_NOTE, 3, None).await;
    for event in [&first, &second, &third] {
        source.put(event.clone());
    }
    let view = views.observe(
        [
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(2),
            FilterSnapshot::new().id(first.id()),
        ],
        None,
    );
    source.remove(third.id());
    assert_eq!(ids(&view), vec![second.id(), first.id()]);
    let later_arrival = record(&author, KIND_TEXT_NOTE, 0, None).await;
    source.put(later_arrival.clone());
    assert_eq!(
        ids(&view),
        vec![second.id(), first.id(), later_arrival.id()]
    );
}

#[tokio::test]
async fn held_replacement_and_deletion_route_by_id_without_matching_new_event() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k15");
    let old = record(&alice, KIND_METADATA, 1, Some("rust")).await;
    source.put(old.clone());
    let tagged = views.observe(FilterSnapshot::new().hashtag("rust"), None);
    let exact = views.observe(FilterSnapshot::new().id(old.id()), None);
    let reads = source.reads();
    source.evict();
    source.put(record(&alice, KIND_METADATA, 2, Some("other")).await);
    assert!(ids(&tagged).is_empty());
    assert_eq!(ids(&exact), vec![old.id()]);
    source.put(deletion_of(&alice, old.id(), 3).await);
    assert!(ids(&exact).is_empty());
    assert_eq!(source.reads(), reads);
}

#[tokio::test]
async fn relay_admission_persists_and_metadata_only_updates_do_not_wake() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k16");
    let signed = record(&alice, KIND_TEXT_NOTE, 1, None).await;
    let mut unsigned = (*signed.event).clone();
    unsigned.sig = None;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    // Stored directly: `FavaEvents` verifies an unsigned event a relay shows and drops it.
    source.store(shown_by(&Arc::new(unsigned), &a));
    let view = views.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE),
        Some([a.clone()].into()),
    );
    let confirmed = shown_by(&signed.event, &b);
    let unsigned_revision = view.events().revision();
    source.put(confirmed.clone());
    let event = view.events().snapshot()[0].clone();
    assert!(event.sig.is_some());
    let revision = view.events().revision();
    assert!(revision > unsigned_revision);
    source.put(confirmed);
    assert_eq!(view.events().revision(), revision);
    source.put(shown_by(&event, &a));
    assert_eq!(view.events().revision(), revision);
    source.put(deletion_of(&alice, event.id, 2).await);
    assert!(ids(&view).is_empty());
    view.close();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let done = {
            let mut registry = views.inner.lock().unwrap();
            if registry.views.is_empty() {
                assert!(registry.holders.is_empty());
                // Closing the only observation admitted by `a` drops that relay's routing state.
                assert!(
                    registry
                        .routing
                        .pending(event.id, &[a.clone()].into())
                        .is_empty()
                );
                true
            } else {
                false
            }
        };
        if done {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "detached teardown did not finish"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn exact_id_held_replacement_stays_replaced_after_eviction_and_refilter() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k17");
    let old = record(&alice, KIND_METADATA, 1, None).await;
    source.put(old.clone());
    let filter = Value::new(vec![FilterSnapshot::new().id(old.id())]);
    let view = views.observe(&filter, None);
    let new = record(&alice, KIND_METADATA, 2, None).await;
    source.put(new.clone());
    source.evict();
    assert_eq!(ids(&view), vec![old.id()]);
    // A later same-ID contribution must not reset the interpreted disposition. fava-events
    // sends a replaced version's re-arrival as `superseded`.
    source.put(old);
    let mut changed = view.events().changes();
    filter
        .set(vec![FilterSnapshot::new().id(new.id())])
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), changed.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn restored_version_returns_to_broad_and_exact_observations() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k18");
    let relay = RelayUrl::parse("wss://a.example").unwrap();
    let old = shown_by(&record(&alice, KIND_METADATA, 1, None).await.event, &relay);
    let new = record(&alice, KIND_METADATA, 2, None).await;
    source.put(old.clone());
    let broad = views.observe(FilterSnapshot::new().kind(KIND_METADATA), None);
    let exact = views.observe(FilterSnapshot::new().id(old.id()), None);
    source.put_local(new.clone());
    assert_eq!(ids(&broad), vec![new.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
    // The new version's publication was stopped: it leaves and the old one is current again.
    source.remove(new.id());
    assert_eq!(ids(&broad), vec![old.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
    // Replaced again, the old version leaves the broad observation as before.
    source.put_local(new.clone());
    assert_eq!(ids(&broad), vec![new.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
}

#[tokio::test]
async fn removed_event_is_routed_again_when_it_arrives_again() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = TestAccount::new("k19");
    let relay = RelayUrl::parse("wss://a.example").unwrap();
    let old = shown_by(&record(&alice, KIND_METADATA, 1, None).await.event, &relay);
    let new = record(&alice, KIND_METADATA, 2, None).await;
    let note = record(&alice, KIND_TEXT_NOTE, 3, None).await;
    let view = views.observe(
        FilterSnapshot::new().kinds([KIND_METADATA, KIND_TEXT_NOTE]),
        None,
    );
    source.put(old.clone());
    source.put_local(new.clone());
    source.put_local(note.clone());
    assert_eq!(ids(&view), vec![note.id(), new.id()]);
    // A stopped publication leaves; the relay confirming it later brings it back.
    source.remove(note.id());
    assert_eq!(ids(&view), vec![new.id()]);
    source.put(note.clone());
    assert_eq!(ids(&view), vec![note.id(), new.id()]);
    // The replacement's stop: no observation holds the old version, and it returns anyway.
    source.remove(new.id());
    assert_eq!(ids(&view), vec![note.id(), old.id()]);
}

#[tokio::test]
async fn unrelated_registrations_receive_nothing_from_an_arrival() {
    let source = Source::new();
    let views = source.views.clone();
    let event = record(&TestAccount::new("k20"), KIND_TEXT_NOTE, 1, None).await;
    let observers: Vec<_> = (0u64..1000)
        .map(|index| {
            let mut bytes = [0; 32];
            // Never all zeros: that ID is the one `Source::settle` reads to find the worker idle.
            bytes[..8].copy_from_slice(&(index + 1).to_be_bytes());
            let id = if index == 500 {
                event.id()
            } else {
                EventId::from_byte_array(bytes)
            };
            views.observe(FilterSnapshot::new().id(id), None)
        })
        .collect();
    source.put(event.clone());
    assert_eq!(ids(&observers[500]), vec![event.id()]);
    assert!(
        observers
            .iter()
            .enumerate()
            .all(|(index, observer)| index == 500 || observer.events().revision() == 0)
    );
}

#[tokio::test]
async fn routed_slots_are_rematched_after_a_concurrent_refilter() {
    let registry = Source::new().views;
    let view = registry.observe(
        [
            FilterSnapshot::new().kind(KIND_METADATA),
            FilterSnapshot::new().kind(KIND_TEXT_NOTE),
        ],
        None,
    );
    let event = record(&TestAccount::new("k21"), KIND_TEXT_NOTE, 1, None).await;
    let prepared = PreparedEvent::new(&event.event);
    let (slots, generation) = {
        let mut registry = registry.inner.lock().unwrap();
        let contexts = registry.routing.pending(event.id(), &BTreeSet::new());
        (
            registry.routing.matching(&prepared, &contexts, None)[&view.inner.id].clone(),
            registry.routing.generation(view.inner.id),
        )
    };
    assert_eq!(slots, vec![1]);
    view.inner
        .refilter(&[FilterSnapshot::new().kind(KIND_METADATA)]);
    let change = change(&event);
    view.inner
        .apply(&change, &slots, generation, &OnceCell::new());
    assert!(ids(&view).is_empty());

    let generation = registry
        .inner
        .lock()
        .unwrap()
        .routing
        .generation(view.inner.id);
    view.inner
        .refilter(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    view.inner.apply(&change, &[], generation, &OnceCell::new());
    assert_eq!(ids(&view), vec![event.id()]);
}

/// Blocks every cache read until released, to hold a backfill read open.
struct GatedReads {
    captured: mpsc::Sender<()>,
    resume: Mutex<mpsc::Receiver<()>>,
    cache: Arc<TestCache>,
}
impl EventCache for GatedReads {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        let records = self.cache.query(filters, admitted);
        self.captured.send(()).unwrap();
        self.resume.lock().unwrap().recv().unwrap();
        records
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        self.cache.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
        self.cache.is_deleted(id, author)
    }
    fn count(&self) -> Result<u64, CacheError> {
        self.cache.count()
    }
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        self.cache.set_intended_relays(id, relays);
    }
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.cache.intended_relays(id)
    }
    fn write(&self, change: &[EventChange]) {
        self.cache.write(change);
    }
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.cache.stop(stopped, unmark);
    }
    fn flush(&self) {
        self.cache.flush();
    }
}

#[tokio::test]
async fn initial_backfill_read_has_routing_before_its_snapshot_returns() {
    let (captured, snapshot) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let cache = TestCache::new();
    let registry = observations(Arc::new(GatedReads {
        captured,
        resume: Mutex::new(resume),
        cache: Arc::clone(&cache),
    }));
    let events = registry.events.clone();
    let opener = registry.clone();
    let opening = std::thread::spawn(move || {
        opener.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None)
    });
    snapshot.recv().unwrap();
    let event = record(&TestAccount::new("k22"), KIND_TEXT_NOTE, 1, None).await;
    {
        let mut registry = registry.inner.lock().unwrap();
        let contexts = registry.routing.pending(event.id(), &BTreeSet::new());
        assert_eq!(
            registry
                .routing
                .matching(&PreparedEvent::new(&event.event), &contexts, None)
                .len(),
            1
        );
    }
    events.accept(event.clone());
    // Releases: open backfill read, held-copy lookup in verify_event, and worker settle read.
    release.send(()).unwrap();
    release.send(()).unwrap();
    release.send(()).unwrap();
    let view = opening.join().unwrap();
    cache.settle(&events);
    assert_eq!(ids(&view), vec![event.id()]);
}

#[tokio::test]
async fn limits_cap_backfill_only_and_older_live_events_join_without_eviction() {
    let source = Source::new();
    let registry = source.views.clone();
    let keys = TestAccount::new("k23");
    let stored = record(&keys, KIND_TEXT_NOTE, 10, None).await;
    source.put(stored.clone());
    let view = registry.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1), None);
    let zero = registry.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(0), None);
    assert_eq!(ids(&view), vec![stored.id()]);
    assert!(ids(&zero).is_empty());
    let older = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    source.put(older.clone());
    assert_eq!(ids(&view), vec![stored.id(), older.id()]);
    assert_eq!(ids(&zero), vec![older.id()]);
    let newer = record(&keys, KIND_TEXT_NOTE, 11, None).await;
    source.put(newer.clone());
    assert_eq!(ids(&view), vec![newer.id(), stored.id(), older.id()]);
    assert_eq!(ids(&zero), vec![newer.id(), older.id()]);
    source.remove(stored.id());
    assert_eq!(ids(&view), vec![newer.id(), older.id()]);
}

#[tokio::test]
async fn refilter_preserves_matching_held_events_and_limits_only_new_backfill() {
    let source = Source::new();
    let registry = source.views.clone();
    let keys = TestAccount::new("k24");
    let first = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let second = record(&keys, KIND_TEXT_NOTE, 2, None).await;
    let view = registry.observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1), None);
    source.put(first.clone());
    source.put(second.clone());
    let third = record(&keys, KIND_TEXT_NOTE, 3, None).await;
    let fourth = record(&keys, KIND_TEXT_NOTE, 4, None).await;
    source.evict();
    source.store(third);
    source.store(fourth.clone());
    view.inner
        .refilter(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(0)]);
    assert_eq!(ids(&view), vec![second.id(), first.id()]);
    view.inner
        .refilter(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1)]);
    assert_eq!(ids(&view), vec![fourth.id(), second.id(), first.id()]);
}

#[tokio::test]
async fn later_relay_association_can_admit_a_previously_unselected_event() {
    let source = Source::new();
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let event = record(&TestAccount::new("k25"), KIND_TEXT_NOTE, 1, None).await;
    let view = source.views.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(0),
        Some([a.clone()].into()),
    );
    source.put(shown_by(&event.event, &b));
    assert!(ids(&view).is_empty());
    source.put(shown_by(&event.event, &a));
    assert_eq!(ids(&view), vec![event.id()]);
}

#[tokio::test]
async fn included_backfill_has_complete_filter_justification_even_with_zero_exact_limit() {
    let source = Source::new();
    let keys = TestAccount::new("k26");
    let old = record(&keys, KIND_METADATA, 1, None).await;
    source.put(old.clone());
    let view = source.views.observe(
        [
            FilterSnapshot::new().kind(KIND_METADATA),
            FilterSnapshot::new().id(old.id()).limit(0),
        ],
        None,
    );
    source.evict();
    source.put(record(&keys, KIND_METADATA, 2, None).await);
    assert!(ids(&view).contains(&old.id()));
    let revision = view.events().revision();
    source.put(old);
    assert_eq!(view.events().revision(), revision);
}

#[tokio::test]
async fn memo_invalidation_admits_new_views_and_eviction_only_recomputes() {
    let source = Source::new();
    let registry = source.views.clone();
    let keys = TestAccount::new("k27");
    let event = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let filter = FilterSnapshot::new()
        .author(keys.public_key())
        .since(Timestamp::from_secs(2));
    let rejected = registry.observe(filter, None);
    source.put(event.clone());
    source.put(event.clone());
    assert!(ids(&rejected).is_empty());
    let late = registry.observe(FilterSnapshot::new().id(event.id()), None);
    source.put(event.clone());
    assert_eq!(ids(&late), vec![event.id()]);
    late.close();
    // A finite computation cache may forget this negative; normal matching remains authoritative.
    for index in 0..16_385u64 {
        let mut different = (*event.event).clone();
        let mut id = [0; 32];
        id[..8].copy_from_slice(&index.to_le_bytes());
        different.id = EventId::from_byte_array(id);
        registry.events.accept(wrap(different));
    }
    source.put(event.clone());
    assert!(ids(&rejected).is_empty());
    rejected.close();
    // The last close leaves no routing state behind.
    let mut registry = registry.inner.lock().unwrap();
    assert!(
        registry
            .routing
            .pending(event.id(), &BTreeSet::new())
            .is_empty()
    );
}

#[tokio::test]
async fn callback_can_query_open_an_observation_change_filters_and_close_itself() {
    let source = Source::new();
    let registry = source.views.0.clone();
    let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_METADATA)]);
    let held = Arc::new(Mutex::new(None::<Observation>));
    let received = Arc::new(Mutex::new(Vec::new()));
    let callback: ObservationChangeCallback = {
        let registry = registry.clone();
        let filters = filters.clone();
        let held = Arc::clone(&held);
        let received = Arc::clone(&received);
        Arc::new(move |change| {
            received.lock().unwrap().push(change.clone());
            assert!(!read(&registry, &[FilterSnapshot::new()], None).is_empty());
            let other = registry.observe(
                FilterSnapshot::new().limit(0).input(),
                None,
                true,
                Arc::new(|_| ObservationAdmission::Accepted),
            );
            other.close();
            filters
                .set(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)])
                .unwrap();
            if !change.removed.is_empty() {
                held.lock().unwrap().as_ref().unwrap().close();
            }
            ObservationAdmission::Accepted
        })
    };
    let observation = registry.observe(filters.live(), None, true, callback);
    *held.lock().unwrap() = Some(observation);
    let keys = TestAccount::new("k28");
    let first = record(&keys, KIND_METADATA, 1, None).await;
    source.put(first.clone());
    // One arrival adds its replacement and removes the held version in one change. Closing
    // from it clears memo state installed before callbacks.
    let second = record(&keys, KIND_METADATA, 2, None).await;
    source.put(second.clone());
    assert_eq!(
        received.lock().unwrap().as_slice(),
        &[
            observed(&[&first.event], &[]),
            observed(&[&second.event], &[first.id()]),
        ]
    );
    let observation = held.lock().unwrap().take().unwrap();
    assert!(observation.filters().is_closed());
    let mut registry = registry.inner.lock().unwrap();
    assert!(
        registry
            .routing
            .pending(first.id(), &BTreeSet::new())
            .is_empty()
    );
}

#[tokio::test]
async fn memo_never_suppresses_held_signature_or_removal_delivery() {
    let source = Source::new();
    let keys = TestAccount::new("k29");
    let signed = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let mut unsigned = (*signed.event).clone();
    unsigned.sig = None;
    let view = source
        .views
        .observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None);
    source.put_local(wrap(unsigned));
    let revision = view.events().revision();
    source.put(signed.clone());
    assert!(view.events().snapshot()[0].sig.is_some());
    assert_eq!(view.events().revision(), revision + 1);
    source.put(deletion_of(&keys, signed.id(), 2).await);
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn refilter_invalidates_a_previously_completed_negative() {
    let source = Source::new();
    let event = record(&TestAccount::new("k30"), KIND_TEXT_NOTE, 1, None).await;
    let view = source
        .views
        .observe(FilterSnapshot::new().kind(KIND_METADATA), None);
    source.put(event.clone());
    view.inner
        .refilter(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(0)]);
    source.put(event.clone());
    assert_eq!(ids(&view), vec![event.id()]);
}

#[tokio::test]
async fn callback_filter_changes_refilter_after_delivery_and_invalidate_completed_work() {
    let source = Source::new();
    let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let output = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let filters = filters.clone();
        let output = Arc::clone(&output);
        Arc::new(move |change| {
            output.lock().unwrap().push(change);
            filters
                .set(vec![FilterSnapshot::new().kind(KIND_METADATA)])
                .unwrap();
            ObservationAdmission::Accepted
        })
    };
    let view = source.views.0.observe(filters.live(), None, true, callback);
    let mut changed = view.filters().changes();
    let event = record(&TestAccount::new("k31"), KIND_TEXT_NOTE, 1, None).await;
    source.put(event.clone());
    changed.changed().await.unwrap();
    assert_eq!(
        view.filters().snapshot()[0].kinds,
        FilterSnapshot::new().kind(KIND_METADATA).kinds
    );
    assert_eq!(
        output.lock().unwrap().as_slice(),
        &[observed(&[&event.event], &[]), observed(&[], &[event.id()])]
    );
}

#[tokio::test]
async fn callback_registration_clears_completion_before_the_next_duplicate() {
    let source = Source::new();
    let registry = source.views.0.clone();
    let late = Arc::new(Mutex::new(None::<Observation>));
    let output = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let registry = registry.clone();
        let late = Arc::clone(&late);
        let output = Arc::clone(&output);
        Arc::new(move |_| {
            let output = Arc::clone(&output);
            *late.lock().unwrap() = Some(registry.observe(
                FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(0).input(),
                None,
                true,
                Arc::new(move |change| {
                    output.lock().unwrap().push(change);
                    ObservationAdmission::Accepted
                }),
            ));
            ObservationAdmission::Accepted
        })
    };
    let first = registry.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        callback,
    );
    let event = record(&TestAccount::new("k32"), KIND_TEXT_NOTE, 1, None).await;
    source.put(event.clone());
    assert!(output.lock().unwrap().is_empty());
    source.put(event.clone());
    assert_eq!(
        output.lock().unwrap().as_slice(),
        &[observed(&[&event.event], &[])]
    );
    first.close();
    late.lock().unwrap().take().unwrap().close();
}

#[tokio::test]
async fn backfill_is_one_change_and_empty_backfill_sends_none() {
    let source = Source::new();
    let keys = TestAccount::new("k33");
    let output = Arc::new(Mutex::new(Vec::new()));
    let collect = |output: &Arc<Mutex<Vec<ObservationChange>>>| {
        let output = Arc::clone(output);
        Arc::new(move |change| {
            output.lock().unwrap().push(change);
            ObservationAdmission::Accepted
        }) as ObservationChangeCallback
    };
    let empty = source.views.0.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        collect(&output),
    );
    assert!(output.lock().unwrap().is_empty());
    empty.close();
    let first = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let second = record(&keys, KIND_TEXT_NOTE, 2, None).await;
    source.put(first.clone());
    source.put(second.clone());
    let _view = source.views.0.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        collect(&output),
    );
    let received = output.lock().unwrap();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].added_or_updated.len(), 2);
    assert!(received[0].removed.is_empty());
}

#[tokio::test]
async fn an_observation_follows_a_filter_the_app_changes() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("fe");
    let note = record(&keys, KIND_TEXT_NOTE, 1, None).await;
    let article = record(&keys, 30023, 2, None).await;
    source.store(note.clone());
    source.store(article.clone());
    let filter = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let view = views.observe(&filter, None);
    assert_eq!(ids(&view), vec![note.id()]);
    let mut changed = view.events().changes();
    filter
        .set(vec![FilterSnapshot::new().kinds([KIND_TEXT_NOTE, 30023])])
        .unwrap();
    changed.changed().await.unwrap();
    assert_eq!(ids(&view), vec![article.id(), note.id()]);
}

#[tokio::test]
async fn a_refilter_to_equal_delivered_filters_reads_and_wakes_nothing() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = TestAccount::new("k-equal");
    source.put(record(&keys, KIND_TEXT_NOTE, 1, None).await);
    let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let view = views.observe(filters.clone(), None);
    assert_eq!(*view.delivered().snapshot(), Some(filters.clone()));
    let (reads, delivered, committed) = (
        source.reads(),
        view.delivered().revision(),
        view.filters().revision(),
    );
    view.inner.refilter(&filters);
    assert_eq!(source.reads(), reads);
    assert_eq!(view.delivered().revision(), delivered);
    assert_eq!(view.filters().revision(), committed);
}

#[tokio::test]
async fn closing_a_view_closes_delivered_at_its_last_filters() {
    let source = Source::new();
    let filters = vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)];
    let view = source.views.clone().observe(filters.clone(), None);
    let delivered = view.delivered();
    assert!(!delivered.is_closed());
    view.inner.close();
    assert!(delivered.is_closed());
    assert_eq!(*delivered.snapshot(), Some(filters));
}

#[tokio::test]
async fn delivered_is_none_while_a_refilter_delivers_and_names_the_filters_after() {
    let source = Source::new();
    let keys = TestAccount::new("k-delivered");
    source.put(record(&keys, KIND_METADATA, 1, None).await);
    let (notes, profiles) = (
        vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)],
        vec![FilterSnapshot::new().kind(KIND_METADATA)],
    );
    let input = Value::new(notes.clone());
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let handle: Arc<std::sync::OnceLock<Live<Option<Vec<FilterSnapshot>>>>> = Arc::default();
    let observation = source.views.0.observe(
        input.live(),
        None,
        true,
        Arc::new({
            let (seen, handle) = (Arc::clone(&seen), Arc::clone(&handle));
            move |_| {
                if let Some(delivered) = handle.get() {
                    seen.lock().unwrap().push((*delivered.snapshot()).clone());
                }
                ObservationAdmission::Accepted
            }
        }),
    );
    assert!(handle.set(observation.delivered()).is_ok());
    let mut changes = observation.delivered().changes();
    input.set(profiles.clone()).unwrap();
    while *observation.delivered().snapshot() != Some(profiles.clone()) {
        changes.changed().await.unwrap();
    }
    assert_eq!(*seen.lock().unwrap(), vec![None]);
    // Away and back: every change of the way back is delivered while the marker reads `None`.
    input.set(notes.clone()).unwrap();
    while *observation.delivered().snapshot() != Some(notes.clone()) {
        changes.changed().await.unwrap();
    }
    assert!(seen.lock().unwrap().iter().all(Option::is_none));
}

#[tokio::test]
async fn query_propagates_cache_error_while_observe_degrades_to_empty_backfill() {
    struct AlwaysFailCache;
    impl EventCache for AlwaysFailCache {
        fn query(
            &self,
            _: &[FilterSnapshot],
            _: Option<&BTreeSet<RelayUrl>>,
        ) -> Result<Vec<EventWithRelays>, CacheError> {
            Err(CacheError("storage unavailable".into()))
        }
        fn latest(&self, _: &Coordinate) -> Result<CoordinateState, CacheError> {
            Err(CacheError("storage unavailable".into()))
        }
        fn is_deleted(&self, _: &EventId, _: &PublicKey) -> Result<bool, CacheError> {
            Err(CacheError("storage unavailable".into()))
        }
        fn count(&self) -> Result<u64, CacheError> {
            Err(CacheError("storage unavailable".into()))
        }
        fn set_intended_relays(&self, _: EventId, _: BTreeSet<RelayUrl>) {}
        fn intended_relays(&self, _: &EventId) -> BTreeSet<RelayUrl> {
            BTreeSet::new()
        }
        fn write(&self, _: &[EventChange]) {}
        fn stop(&self, _: &Event, _: &[DeletionTarget]) {}
        fn flush(&self) {}
    }

    let views = observations(Arc::new(AlwaysFailCache));
    assert_eq!(
        views.query(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE)], None),
        Err(CacheError("storage unavailable".into()))
    );

    let filters = Value::new(vec![FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
    let view = views.observe(&filters, None);
    assert!(ids(&view).is_empty());

    // Dynamic refilter also degrades gracefully without panicking.
    let mut delivered = view.delivered().changes();
    let next = vec![FilterSnapshot::new().kind(KIND_METADATA)];
    filters.set(next.clone()).unwrap();
    while *view.delivered().snapshot() != Some(next.clone()) {
        delivered.changed().await.unwrap();
    }
    assert!(ids(&view).is_empty());
}

#[tokio::test]
async fn detached_teardown_closes_in_o1_even_while_selection_is_locked() {
    let source = Source::new();
    let keys = TestAccount::new("k-teardown");
    let view = source
        .views
        .observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None);
    for ts in 1..=200 {
        source.put(record(&keys, KIND_TEXT_NOTE, ts, None).await);
    }
    assert_eq!(source.views.open(), 1);

    // Hold the view's selection lock to prove `close()` returns immediately without blocking on
    // selection or registry teardown.
    let guard = view.inner.selection.lock().unwrap();
    view.close();
    assert_eq!(source.views.open(), 0);
    assert!(view.filters().is_closed());
    assert!(view.state().is_closed());
    drop(guard);

    // Wait briefly for the detached teardown worker to drain registry.views/routing/holders.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let cleaned = {
            let registry = source.views.inner.lock().unwrap();
            registry.views.is_empty() && registry.holders.is_empty()
        };
        if cleaned {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "detached teardown did not clean up registry"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }

    // Events arriving after close never reach the closed view.
    let after = record(&keys, KIND_TEXT_NOTE, 201, None).await;
    source.put(after);
    assert_eq!(source.views.open(), 0);
}

#[tokio::test]
async fn backpressured_view_does_not_stall_healthy_views_and_drains_on_notify() {
    let source = Source::new();
    let keys = TestAccount::new("k-backpressure");

    let notify = Arc::new(tokio::sync::Notify::new());
    let paused = Arc::new(AtomicBool::new(true));
    let slow_received = Arc::new(Mutex::new(Vec::<EventId>::new()));

    let slow = source.views.0.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        {
            let notify = Arc::clone(&notify);
            let paused = Arc::clone(&paused);
            let slow_received = Arc::clone(&slow_received);
            Arc::new(move |change| {
                if paused.load(Ordering::Acquire) {
                    return ObservationAdmission::Backpressured(Arc::clone(&notify));
                }
                let mut out = slow_received.lock().unwrap();
                for event in change.added_or_updated {
                    out.push(event.id);
                }
                ObservationAdmission::Accepted
            })
        },
    );
    let healthy = source
        .views
        .observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None);

    let mut expected = Vec::new();
    for ts in 1..=25 {
        let ev = record(&keys, KIND_TEXT_NOTE, ts, None).await;
        expected.push(ev.id());
        source.put(ev);
    }

    // Healthy view received all 25 events immediately with zero stall.
    assert_eq!(ids(&healthy).len(), 25);
    // Slow view is still paused and Complete (25 <= MAX_PENDING_CHANGES).
    assert!(slow_received.lock().unwrap().is_empty());
    assert_eq!(*slow.state().snapshot(), ObservationState::Complete);

    // Unpause slow consumer and notify: all 25 pending events drain in FIFO order.
    paused.store(false, Ordering::Release);
    notify.notify_one();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while slow_received.lock().unwrap().len() < 25 {
        assert!(
            std::time::Instant::now() < deadline,
            "backpressured view did not drain pending changes"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(*slow_received.lock().unwrap(), expected);
    assert_eq!(*slow.state().snapshot(), ObservationState::Complete);
}

#[tokio::test]
async fn backpressure_overflow_drops_pending_and_surfaces_incomplete() {
    let source = Source::new();
    let keys = TestAccount::new("k-overflow");

    let notify = Arc::new(tokio::sync::Notify::new());
    let slow = source.views.0.observe_with_capacity(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        8,
        {
            let notify = Arc::clone(&notify);
            Arc::new(move |_| ObservationAdmission::Backpressured(Arc::clone(&notify)))
        },
    );
    let healthy = source
        .views
        .observe(FilterSnapshot::new().kind(KIND_TEXT_NOTE), None);

    assert_eq!(*slow.state().snapshot(), ObservationState::Complete);

    // 8 distinct events fit in the bounded in-memory buffer.
    for ts in 1..=8 {
        source.put(record(&keys, KIND_TEXT_NOTE, ts, None).await);
    }
    assert_eq!(*slow.state().snapshot(), ObservationState::Complete);

    // The 9th distinct event overflows the bounded buffer and transitions to Incomplete.
    source.put(record(&keys, KIND_TEXT_NOTE, 9, None).await);
    assert_eq!(
        *slow.state().snapshot(),
        ObservationState::Incomplete {
            reason: IncompleteReason::BackpressureOverflow,
        }
    );
    // Healthy sibling view is completely unaffected.
    assert_eq!(ids(&healthy).len(), 9);
}

#[tokio::test]
async fn admission_closed_closes_view_without_blocking() {
    let source = Source::new();
    let keys = TestAccount::new("k-closed-admission");
    let view = source.views.0.observe(
        FilterSnapshot::new().kind(KIND_TEXT_NOTE).input(),
        None,
        true,
        Arc::new(|_| ObservationAdmission::Closed),
    );
    assert_eq!(source.views.open(), 1);
    source.put(record(&keys, KIND_TEXT_NOTE, 1, None).await);
    assert_eq!(source.views.open(), 0);
    assert!(view.filters().is_closed());
}
