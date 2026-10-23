use super::*;
use crate::support::{CollectedObservation, Source, TestCache, observations};
use fava_event_model::{CoordinateState, Event, EventRecord};
use fava_event_store::{CacheWrite, EventCache};
use nostr::prelude::{
    Coordinate, EventBuilder, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};
use std::sync::mpsc;

fn record(keys: &Keys, kind: Kind, at: u64, tag: Option<&str>) -> EventRecord {
    let mut builder =
        EventBuilder::new(kind, at.to_string()).custom_created_at(Timestamp::from_secs(at));
    if let Some(tag) = tag {
        builder = builder.tag(Tag::parse(["t", tag]).unwrap());
    }
    let event: Event = builder.finalize(keys).unwrap().into();
    EventRecord::new(Arc::new(event), BTreeMap::new())
}
fn ids(observation: &CollectedObservation) -> Vec<EventId> {
    observation
        .events()
        .snapshot()
        .iter()
        .map(|event| event.id)
        .collect()
}

#[test]
fn replacement_moves_tag_views_but_preserves_explicit_ids_per_filter() {
    let source = Source::new();
    let views = source.views.clone();
    let author = Keys::generate();
    let first = record(&author, Kind::from(30000), 1, Some("rust"));
    source.put(first.clone());
    let rust = views.observe(Filter::new().hashtag("rust"), None);
    let other = views.observe(Filter::new().hashtag("not-rust"), None);
    let latest = views.observe(Filter::new().kind(Kind::from(30000)), None);
    let exact = views.observe(Filter::new().id(first.id()), None);
    let mixed_filters = vec![
        Filter::new().id(first.id()),
        Filter::new().kind(Kind::from(30000)),
    ];
    let mixed = views.observe(mixed_filters.clone(), None);
    let exact_revision = exact.events().capture().revision();
    let second = record(&author, Kind::from(30000), 2, Some("not-rust"));
    source.put(second.clone());
    assert!(ids(&rust).is_empty());
    assert_eq!(ids(&other), vec![second.id()]);
    assert_eq!(ids(&latest), vec![second.id()]);
    assert_eq!(ids(&exact), vec![first.id()]);
    assert_eq!(exact.events().capture().revision(), exact_revision);
    assert_eq!(ids(&mixed), vec![second.id(), first.id()]);
    assert_eq!(
        views
            .query(&mixed_filters, None)
            .iter()
            .map(|event| event.id)
            .collect::<Vec<_>>(),
        ids(&mixed)
    );
    let third = record(&author, Kind::from(30000), 3, None);
    source.put(third.clone());
    assert!(ids(&other).is_empty());
    assert_eq!(ids(&latest), vec![third.id()]);
    assert_eq!(ids(&exact), vec![first.id()]);
}

#[test]
fn removal_keeps_limit_unfilled_and_unrelated_input_does_not_rebackfill() {
    let source = Source::new();
    let views = source.views.clone();
    let author = Keys::generate();
    let first = record(&author, Kind::TextNote, 1, None);
    let second = record(&author, Kind::TextNote, 2, None);
    source.put(first.clone());
    source.put(second.clone());
    let filters = vec![Filter::new().kind(Kind::TextNote).limit(1)];
    let view = views.observe(filters.clone(), None);
    assert_eq!(ids(&view), vec![second.id()]);
    let reads = source.reads();
    source.put(record(&author, Kind::Metadata, 3, None));
    assert_eq!(source.reads(), reads);
    source.remove(second.id());
    assert!(ids(&view).is_empty());
}

#[test]
fn live_results_survive_eviction_until_removed_including_pinned_ids() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = Keys::generate();
    let first = record(&keys, Kind::TextNote, 1, None);
    source.put(first.clone());
    let ordinary = views.observe(Filter::new().kind(Kind::TextNote), None);
    let pinned = views.observe(Filter::new().id(first.id()), None);
    source.evict();
    let next = record(&keys, Kind::TextNote, 2, None);
    source.put(next.clone());
    assert_eq!(ids(&ordinary), vec![next.id(), first.id()]);
    source.remove(first.id());
    assert_eq!(ids(&ordinary), vec![next.id()]);
    assert!(ids(&pinned).is_empty());
}

#[test]
fn relay_admission_precedes_limits_on_coherent_query_results() {
    let source = Source::new();
    let views = source.views.clone();
    let relay = RelayUrl::parse("wss://admitted.example").unwrap();
    let older = record(&Keys::generate(), Kind::TextNote, 1, None);
    let older = EventRecord::new(
        Arc::clone(older.event()),
        BTreeMap::from([(relay.clone(), None)]),
    );
    let newer = record(&Keys::generate(), Kind::TextNote, 2, None);
    source.store(older.clone());
    source.store(newer);
    let filter = Filter::new().kind(Kind::TextNote).limit(1);
    let admitted = BTreeSet::from([relay]);
    assert_eq!(
        views.query(std::slice::from_ref(&filter), Some(&admitted)),
        vec![Arc::clone(older.event())]
    );
    let observation = views.observe(filter, Some(admitted));
    assert_eq!(
        observation.events().snapshot().as_ref().as_ref(),
        &[Arc::clone(older.event())]
    );
}

#[test]
fn intended_relay_facts_and_unsigned_updates_use_normal_results() {
    let source = Source::new();
    let views = source.views.clone();
    let relay = RelayUrl::parse("wss://one.example").unwrap();
    let keys = Keys::generate();
    let signed = record(&keys, Kind::TextNote, 1, None);
    let mut unsigned = (**signed.event()).clone();
    unsigned.sig = None;
    let unsigned = EventRecord::new(Arc::new(unsigned), BTreeMap::from([(relay.clone(), None)]));
    source.put(unsigned);
    let view = views.observe(
        Filter::new().kind(Kind::TextNote),
        Some(BTreeSet::from([relay.clone()])),
    );
    assert_eq!(ids(&view), vec![signed.id()]);
    assert!(view.events().snapshot()[0].sig.is_none());
    let signed = EventRecord::new(
        Arc::clone(signed.event()),
        BTreeMap::from([(relay, Some(Timestamp::from_secs(2)))]),
    );
    source.put(signed);
    assert!(view.events().snapshot()[0].sig.is_some());
}

#[tokio::test]
async fn live_filters_refilter_same_view_and_close_ends_signals() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = Keys::generate();
    let note = record(&keys, Kind::TextNote, 1, None);
    let profile = record(&keys, Kind::Metadata, 2, None);
    source.put(note.clone());
    source.put(profile.clone());
    let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
    let view = views.observe(FilterInput::live(filters.live()), None);
    let mut changed = view.events().changes();
    filters
        .set(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();
    changed.changed().await.unwrap();
    assert_eq!(ids(&view), vec![profile.id()]);
    view.close();
    assert!(changed.changed().await.is_err());
}

#[test]
fn explicit_id_does_not_bypass_expiry_or_deletion() {
    let source = Source::new();
    let views = source.views.clone();
    let keys = Keys::generate();
    let event = record(&keys, Kind::TextNote, 1, None);
    source.put(event.clone());
    let view = views.observe(Filter::new().id(event.id()), None);
    let deletion: Event = EventBuilder::new(Kind::EventDeletion, "")
        .tag(Tag::parse(["e", &event.id().to_hex()]).unwrap())
        .custom_created_at(Timestamp::from_secs(2))
        .finalize(&keys)
        .unwrap()
        .into();
    source.put(EventRecord::new(Arc::new(deletion), BTreeMap::new()));
    assert!(ids(&view).is_empty());
    let expired: Event = EventBuilder::new(Kind::TextNote, "expired")
        .tag(Tag::parse(["expiration", "1"]).unwrap())
        .finalize(&keys)
        .unwrap()
        .into();
    let expired = EventRecord::new(Arc::new(expired), BTreeMap::new());
    source.put(expired.clone());
    assert!(
        views
            .query(&[Filter::new().id(expired.id())], None)
            .is_empty()
    );
}

#[test]
fn resolved_deletion_reaches_evicted_holders_without_refill() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let events: Vec<_> = (1..=21)
        .map(|at| record(&alice, Kind::TextNote, at, None))
        .collect();
    for event in &events {
        source.put(event.clone());
    }
    let view = views.observe(Filter::new().kind(Kind::TextNote).limit(20), None);
    let target = events.last().unwrap();
    let exact = views.observe(Filter::new().id(target.id()), None);
    assert_eq!(ids(&view).len(), 20);
    let reads = source.reads();
    source.evict();
    // Empty tags deliberately prove the view applies the resolved ID, not NIP-09 parsing.
    let deletion = record(&alice, Kind::EventDeletion, 22, None);
    views.update(EventChange {
        event: Some(deletion.into()),
        deletes: vec![target.id()],
        ..Default::default()
    });
    assert_eq!(ids(&view).len(), 19);
    assert!(ids(&exact).is_empty());
    assert_eq!(source.reads(), reads);
    source.put(record(&alice, Kind::TextNote, 23, None));
    assert_eq!(ids(&view).len(), 20);
}

#[test]
fn alternatives_are_indexed_once_and_residual_constraints_still_apply() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let bob = Keys::generate();
    let filter = Filter::new()
        .authors([alice.public_key(), bob.public_key()])
        .kinds([Kind::TextNote, Kind::Metadata])
        .hashtags(["rust", "nostr"])
        .since(Timestamp::from_secs(10))
        .until(Timestamp::from_secs(20));
    let constrained = views.observe(filter, None);
    let tags = views.observe(Filter::new().hashtags(["rust", "nostr"]), None);
    let event: Event = EventBuilder::new(Kind::Metadata, "both tags")
        .tags([
            Tag::hashtag("nostr"),
            Tag::hashtag("rust"),
            Tag::hashtag("nostr"),
        ])
        .custom_created_at(Timestamp::from_secs(20))
        .finalize(&bob)
        .unwrap()
        .into();
    let event = EventRecord::new(Arc::new(event), Default::default());
    burst::work(|work| *work = Default::default());
    views.update(EventChange {
        event: Some(event.clone().into()),
        ..Default::default()
    });
    assert_eq!(ids(&constrained), vec![event.id()]);
    assert_eq!(ids(&tags), vec![event.id()]);
    burst::work(|work| assert_eq!(work.predicates, 2, "one full match per indexed filter"));
    let late = record(&bob, Kind::TextNote, 21, Some("nostr"));
    views.update(EventChange {
        event: Some(late.clone().into()),
        ..Default::default()
    });
    assert_eq!(ids(&constrained), vec![event.id()]);
    assert_eq!(ids(&tags), vec![late.id(), event.id()]);
}

#[test]
fn backfill_limits_apply_independently_before_combining_filters() {
    let source = Source::new();
    let views = source.views.clone();
    let author = Keys::generate();
    let first = record(&author, Kind::TextNote, 1, None);
    let second = record(&author, Kind::TextNote, 2, None);
    let third = record(&author, Kind::TextNote, 3, None);
    for event in [&first, &second, &third] {
        source.put(event.clone());
    }
    let view = views.observe(
        [
            Filter::new().kind(Kind::TextNote).limit(2),
            Filter::new().id(first.id()),
        ],
        None,
    );
    source.remove(third.id());
    assert_eq!(ids(&view), vec![second.id(), first.id()]);
    let later_arrival = record(&author, Kind::TextNote, 0, None);
    source.put(later_arrival.clone());
    assert_eq!(
        ids(&view),
        vec![second.id(), first.id(), later_arrival.id()]
    );
}

#[test]
fn held_replacement_and_deletion_route_by_id_without_matching_new_event() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let old = record(&alice, Kind::Metadata, 1, Some("rust"));
    source.put(old.clone());
    let tagged = views.observe(Filter::new().hashtag("rust"), None);
    let exact = views.observe(Filter::new().id(old.id()), None);
    let reads = source.reads();
    source.evict();
    views.update(EventChange {
        event: Some(record(&alice, Kind::Metadata, 2, Some("other")).into()),
        replaces: vec![old.id()],
        ..Default::default()
    });
    assert!(ids(&tagged).is_empty());
    assert_eq!(ids(&exact), vec![old.id()]);
    views.update(EventChange {
        deletes: vec![old.id()],
        ..Default::default()
    });
    assert!(ids(&exact).is_empty());
    assert_eq!(source.reads(), reads);
}

#[test]
fn relay_admission_persists_and_metadata_only_updates_do_not_wake() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let signed = record(&alice, Kind::TextNote, 1, None);
    let mut unsigned = (**signed.event()).clone();
    unsigned.sig = None;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let view = views.observe(Filter::new().kind(Kind::TextNote), Some([a.clone()].into()));
    views.update(EventChange {
        event: Some(EventRecord::new(Arc::new(unsigned), [(a.clone(), None)].into()).into()),
        ..Default::default()
    });
    let confirmed = EventRecord::new(
        Arc::clone(signed.event()),
        [(b.clone(), Some(Timestamp::from_secs(2)))].into(),
    );
    let unsigned_revision = view.events().revision();
    views.update(EventChange {
        event: Some(confirmed.clone().into()),
        ..Default::default()
    });
    let event = view.events().snapshot()[0].clone();
    assert!(event.sig.is_some());
    let revision = view.events().revision();
    assert!(revision > unsigned_revision);
    views.update(EventChange {
        event: Some(confirmed.into()),
        ..Default::default()
    });
    assert_eq!(view.events().revision(), revision);
    views.update(EventChange {
        event: Some(
            EventRecord::new(
                Arc::clone(&event),
                [(a.clone(), Some(Timestamp::from_secs(3)))].into(),
            )
            .into(),
        ),
        ..Default::default()
    });
    assert_eq!(view.events().revision(), revision);
    views.update(EventChange {
        deletes: vec![event.id],
        ..Default::default()
    });
    assert!(ids(&view).is_empty());
    view.close();
    let mut registry = views.inner.lock().unwrap();
    assert!(registry.holders.is_empty());
    let contexts = registry.routing.pending(event.id, &BTreeSet::new());
    assert!(
        registry
            .routing
            .matching(&event, &PreparedEvent::new(&event), &contexts, None)
            .is_empty()
    );
}

#[tokio::test]
async fn exact_id_held_replacement_stays_replaced_after_eviction_and_refilter() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let old = record(&alice, Kind::Metadata, 1, None);
    source.put(old.clone());
    let filters = Value::new(vec![Filter::new().id(old.id())]);
    let view = views.observe(FilterInput::live(filters.live()), None);
    source.put(record(&alice, Kind::Metadata, 2, None));
    source.evict();
    assert_eq!(ids(&view), vec![old.id()]);
    // A later same-ID contribution must not reset the interpreted disposition. fava-events
    // sends a replaced version's re-arrival as `superseded`; only a current version (a stopped
    // replacement gave it back) arrives unmarked.
    views.update(EventChange {
        event: Some(old.into()),
        superseded: true,
        ..Default::default()
    });
    let mut changed = view.events().changes();
    filters
        .set(vec![Filter::new().kind(Kind::Metadata)])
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
    let alice = Keys::generate();
    let old = record(&alice, Kind::Metadata, 1, None);
    let new = record(&alice, Kind::Metadata, 2, None);
    source.put(old.clone());
    let broad = views.observe(Filter::new().kind(Kind::Metadata), None);
    let exact = views.observe(Filter::new().id(old.id()), None);
    source.put(new.clone());
    assert_eq!(ids(&broad), vec![new.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
    // The new version's publication was stopped: it leaves and the old one is current again.
    views.update(EventChange {
        event: Some(old.clone().into()),
        deletes: vec![new.id()],
        ..Default::default()
    });
    assert_eq!(ids(&broad), vec![old.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
    // Replaced again, the old version leaves the broad observation as before.
    views.update(EventChange {
        event: Some(new.clone().into()),
        replaces: vec![old.id()],
        ..Default::default()
    });
    assert_eq!(ids(&broad), vec![new.id()]);
    assert_eq!(ids(&exact), vec![old.id()]);
}

#[tokio::test]
async fn removed_event_is_routed_again_when_it_arrives_again() {
    let source = Source::new();
    let views = source.views.clone();
    let alice = Keys::generate();
    let old = record(&alice, Kind::Metadata, 1, None);
    let new = record(&alice, Kind::Metadata, 2, None);
    let note = record(&alice, Kind::TextNote, 3, None);
    let view = views.observe(Filter::new().kinds([Kind::Metadata, Kind::TextNote]), None);
    source.put(old.clone());
    source.put(new.clone());
    source.put(note.clone());
    assert_eq!(ids(&view), vec![note.id(), new.id()]);
    // A stopped publication leaves; the relay confirming it later brings it back.
    views.update(EventChange {
        deletes: vec![note.id()],
        ..Default::default()
    });
    assert_eq!(ids(&view), vec![new.id()]);
    views.update(EventChange {
        event: Some(note.clone().into()),
        ..Default::default()
    });
    assert_eq!(ids(&view), vec![note.id(), new.id()]);
    // The replacement's stop: no observation holds the old version, and it returns anyway.
    views.update(EventChange {
        event: Some(old.clone().into()),
        deletes: vec![new.id()],
        ..Default::default()
    });
    assert_eq!(ids(&view), vec![note.id(), old.id()]);
}

#[test]
fn unrelated_registrations_are_not_considered_for_each_arrival() {
    let views = Source::new().views;
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    let observers: Vec<_> = (0u64..1000)
        .map(|index| {
            let mut bytes = [0; 32];
            bytes[..8].copy_from_slice(&index.to_be_bytes());
            let id = if index == 500 {
                event.id()
            } else {
                EventId::from_byte_array(bytes)
            };
            views.observe(Filter::new().id(id), None)
        })
        .collect();
    burst::work(|work| *work = Default::default());
    views.update(EventChange {
        event: Some(event.clone().into()),
        ..Default::default()
    });
    burst::work(|work| {
        assert_eq!(work.candidates, 1);
        assert_eq!(work.predicates, 1);
        assert_eq!(work.updates, 1);
    });
    assert_eq!(ids(&observers[500]), vec![event.id()]);
}

#[test]
fn routed_slots_are_rematched_after_a_concurrent_refilter() {
    let registry = Source::new().views;
    let view = registry.observe(
        [
            Filter::new().kind(Kind::Metadata),
            Filter::new().kind(Kind::TextNote),
        ],
        None,
    );
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    let prepared = PreparedEvent::new(event.event());
    let (slots, generation) = {
        let mut registry = registry.inner.lock().unwrap();
        let contexts = registry.routing.pending(event.id(), &BTreeSet::new());
        (
            registry
                .routing
                .matching(event.event(), &prepared, &contexts, None)[&view.inner.id]
                .clone(),
            registry.routing.generation(view.inner.id),
        )
    };
    assert_eq!(slots, vec![1]);
    view.inner.refilter(&[Filter::new().kind(Kind::Metadata)]);
    let change = EventChange {
        event: Some(event.clone().into()),
        ..Default::default()
    };
    view.inner
        .apply(&change, &slots, generation, &OnceCell::new());
    assert!(ids(&view).is_empty());

    let generation = registry
        .inner
        .lock()
        .unwrap()
        .routing
        .generation(view.inner.id);
    view.inner.refilter(&[Filter::new().kind(Kind::TextNote)]);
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
    fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        let records = self.cache.query(filters);
        self.captured.send(()).unwrap();
        self.resume.lock().unwrap().recv().unwrap();
        records
    }
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
        self.cache.latest(coordinate)
    }
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventRecord>> {
        self.cache.versions(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool> {
        self.cache.is_deleted(id, author)
    }
    fn write(&self, update: CacheWrite) {
        self.cache.write(update);
    }
}

#[test]
fn initial_backfill_read_has_routing_before_its_snapshot_returns() {
    let (captured, snapshot) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let registry = observations(Arc::new(GatedReads {
        captured,
        resume: Mutex::new(resume),
        cache: TestCache::new(),
    }));
    let opener = registry.clone();
    let opening =
        std::thread::spawn(move || opener.observe(Filter::new().kind(Kind::TextNote), None));
    snapshot.recv().unwrap();
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    {
        let mut registry = registry.inner.lock().unwrap();
        let contexts = registry.routing.pending(event.id(), &BTreeSet::new());
        assert_eq!(
            registry
                .routing
                .matching(
                    event.event(),
                    &PreparedEvent::new(event.event()),
                    &contexts,
                    None
                )
                .len(),
            1
        );
    }
    let arrival = event.clone();
    let producer = std::thread::spawn(move || {
        registry.update(EventChange {
            event: Some(arrival.into()),
            ..Default::default()
        })
    });
    release.send(()).unwrap();
    let view = opening.join().unwrap();
    producer.join().unwrap();
    assert_eq!(ids(&view), vec![event.id()]);
}

#[test]
fn limits_cap_backfill_only_and_older_live_events_join_without_eviction() {
    let source = Source::new();
    let registry = source.views.clone();
    let keys = Keys::generate();
    let stored = record(&keys, Kind::TextNote, 10, None);
    source.put(stored.clone());
    let view = registry.observe(Filter::new().kind(Kind::TextNote).limit(1), None);
    let zero = registry.observe(Filter::new().kind(Kind::TextNote).limit(0), None);
    assert_eq!(ids(&view), vec![stored.id()]);
    assert!(ids(&zero).is_empty());
    let older = record(&keys, Kind::TextNote, 1, None);
    source.put(older.clone());
    assert_eq!(ids(&view), vec![stored.id(), older.id()]);
    assert_eq!(ids(&zero), vec![older.id()]);
    let newer = record(&keys, Kind::TextNote, 11, None);
    source.put(newer.clone());
    assert_eq!(ids(&view), vec![newer.id(), stored.id(), older.id()]);
    assert_eq!(ids(&zero), vec![newer.id(), older.id()]);
    source.remove(stored.id());
    assert_eq!(ids(&view), vec![newer.id(), older.id()]);
}

#[test]
fn refilter_preserves_matching_held_events_and_limits_only_new_backfill() {
    let source = Source::new();
    let registry = source.views.clone();
    let keys = Keys::generate();
    let first = record(&keys, Kind::TextNote, 1, None);
    let second = record(&keys, Kind::TextNote, 2, None);
    let view = registry.observe(Filter::new().kind(Kind::TextNote).limit(1), None);
    source.put(first.clone());
    source.put(second.clone());
    let third = record(&keys, Kind::TextNote, 3, None);
    let fourth = record(&keys, Kind::TextNote, 4, None);
    source.evict();
    source.store(third);
    source.store(fourth.clone());
    view.inner
        .refilter(&[Filter::new().kind(Kind::TextNote).limit(0)]);
    assert_eq!(ids(&view), vec![second.id(), first.id()]);
    view.inner
        .refilter(&[Filter::new().kind(Kind::TextNote).limit(1)]);
    assert_eq!(ids(&view), vec![fourth.id(), second.id(), first.id()]);
}

#[test]
fn later_relay_association_can_admit_a_previously_unselected_event() {
    let registry = Source::new().views;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    let view = registry.observe(
        Filter::new().kind(Kind::TextNote).limit(0),
        Some([a.clone()].into()),
    );
    registry.update(EventChange {
        event: Some(EventRecord::new(Arc::clone(event.event()), [(b, None)].into()).into()),
        ..Default::default()
    });
    assert!(ids(&view).is_empty());
    registry.update(EventChange {
        event: Some(EventRecord::new(Arc::clone(event.event()), [(a, None)].into()).into()),
        ..Default::default()
    });
    assert_eq!(ids(&view), vec![event.id()]);
}

#[test]
fn included_backfill_has_complete_filter_justification_even_with_zero_exact_limit() {
    let source = Source::new();
    let keys = Keys::generate();
    let old = record(&keys, Kind::Metadata, 1, None);
    source.put(old.clone());
    let view = source.views.observe(
        [
            Filter::new().kind(Kind::Metadata),
            Filter::new().id(old.id()).limit(0),
        ],
        None,
    );
    source.evict();
    source.put(record(&keys, Kind::Metadata, 2, None));
    assert!(ids(&view).contains(&old.id()));
    let revision = view.events().revision();
    burst::work(|work| *work = Default::default());
    source.views.update(EventChange {
        event: Some(old.into()),
        ..Default::default()
    });
    assert_eq!(view.events().revision(), revision);
    burst::work(|work| assert_eq!(work.predicates, 0));
}

#[test]
fn completed_negatives_are_shared_by_whole_relay_scope_and_skip_tag_preparation() {
    let registry = Source::new().views;
    let a = RelayUrl::parse("wss://a.example").unwrap();
    let b = RelayUrl::parse("wss://b.example").unwrap();
    let keys = Keys::generate();
    let filter = Filter::new().author(keys.public_key()).hashtag("absent");
    let _combined = registry.observe(filter.clone(), Some([a.clone(), b.clone()].into()));
    let _only_b = registry.observe(filter, Some([b.clone()].into()));
    let event = record(&keys, Kind::TextNote, 1, Some("present"));
    let arrival = |relay: RelayUrl| EventChange {
        event: Some(fava_event_model::EventWithRelays {
            event: Arc::clone(event.event()),
            relays: [relay].into(),
        }),
        ..Default::default()
    };
    for relay in [a, b.clone()] {
        burst::work(|work| *work = Default::default());
        registry.update(arrival(relay));
        burst::work(|work| {
            assert_eq!(work.predicates, 1);
            assert_eq!(work.preparations, 1);
        });
    }
    burst::work(|work| *work = Default::default());
    registry.update(arrival(b));
    burst::work(|work| {
        assert_eq!(work.predicates, 0);
        assert_eq!(work.preparations, 0);
    });
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (2, 2));
}

#[test]
fn memo_invalidation_admits_new_views_and_eviction_only_recomputes() {
    let registry = Source::new().views;
    let keys = Keys::generate();
    let event = record(&keys, Kind::TextNote, 1, None);
    let filter = Filter::new()
        .author(keys.public_key())
        .since(Timestamp::from_secs(2));
    let rejected = registry.observe(filter, None);
    let arrival = EventChange {
        event: Some(event.clone().into()),
        ..Default::default()
    };
    registry.update(arrival.clone());
    registry.update(arrival.clone());
    assert!(ids(&rejected).is_empty());
    let late = registry.observe(Filter::new().id(event.id()), None);
    registry.update(arrival.clone());
    assert_eq!(ids(&late), vec![event.id()]);
    late.close();
    // A finite computation cache may forget this negative; normal matching remains authoritative.
    for index in 0..16_385u64 {
        let mut different = (**event.event()).clone();
        let mut id = [0; 32];
        id[..8].copy_from_slice(&index.to_le_bytes());
        different.id = EventId::from_byte_array(id);
        registry.update(EventChange {
            event: Some(fava_event_model::EventWithRelays {
                event: Arc::new(different),
                relays: Default::default(),
            }),
            ..Default::default()
        });
    }
    assert_eq!(
        registry.inner.lock().unwrap().routing.memo_state(),
        (16_384, 1)
    );
    burst::work(|work| *work = Default::default());
    registry.update(arrival);
    burst::work(|work| {
        assert_eq!(work.predicates, 1);
        assert_eq!(work.preparations, 1);
    });
    assert!(ids(&rejected).is_empty());
    rejected.close();
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (0, 0));
}

#[tokio::test]
async fn callback_can_query_open_an_observation_change_filters_and_close_itself() {
    let source = Source::new();
    let registry = source.views.0.clone();
    let filters = Arc::new(Value::new(vec![Filter::new().kind(Kind::Metadata)]));
    let held = Arc::new(Mutex::new(None::<Observation>));
    let received = Arc::new(Mutex::new(Vec::new()));
    let callback: ObservationChangeCallback = {
        let registry = registry.clone();
        let filters = Arc::clone(&filters);
        let held = Arc::clone(&held);
        let received = Arc::clone(&received);
        Arc::new(move |change| {
            received.lock().unwrap().push(change.clone());
            assert!(!registry.query(&[Filter::new()], None).is_empty());
            let other = registry.observe(Filter::new().limit(0), None, Arc::new(|_| {}));
            other.close();
            filters
                .set(vec![Filter::new().kind(Kind::TextNote)])
                .unwrap();
            if matches!(change, ObservationChange::Removed(_)) {
                held.lock().unwrap().as_ref().unwrap().close();
            }
        })
    };
    let observation = registry.observe(FilterInput::live(filters.live()), None, callback);
    *held.lock().unwrap() = Some(observation);
    let keys = Keys::generate();
    let first = record(&keys, Kind::Metadata, 1, None);
    source.put(first.clone());
    // One arrival removes the held version and adds its replacement. Closing on the removal
    // stops the remaining addition and clears memo state installed before callbacks.
    source.put(record(&keys, Kind::Metadata, 2, None));
    assert_eq!(
        received.lock().unwrap().as_slice(),
        &[
            ObservationChange::AddedOrUpdated(Arc::clone(first.event())),
            ObservationChange::Removed(first.id()),
        ]
    );
    let observation = held.lock().unwrap().take().unwrap();
    assert!(observation.filters().is_closed());
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (0, 0));
}

#[test]
fn memo_never_suppresses_held_signature_or_removal_delivery() {
    let registry = Source::new().views;
    let signed = record(&Keys::generate(), Kind::TextNote, 1, None);
    let mut unsigned = (**signed.event()).clone();
    unsigned.sig = None;
    let view = registry.observe(Filter::new().kind(Kind::TextNote), None);
    registry.update(EventChange {
        event: Some(EventRecord::new(Arc::new(unsigned), Default::default()).into()),
        ..Default::default()
    });
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (1, 1));
    let revision = view.events().revision();
    burst::work(|work| *work = Default::default());
    registry.update(EventChange {
        event: Some(signed.clone().into()),
        ..Default::default()
    });
    assert!(view.events().snapshot()[0].sig.is_some());
    assert_eq!(view.events().revision(), revision + 1);
    registry.update(EventChange {
        deletes: vec![signed.id()],
        ..Default::default()
    });
    assert!(ids(&view).is_empty());
    burst::work(|work| {
        assert_eq!(work.predicates, 0);
        assert_eq!(work.preparations, 0);
        assert_eq!(work.updates, 2);
    });
}

#[test]
fn refilter_invalidates_a_previously_completed_negative() {
    let registry = Source::new().views;
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    let view = registry.observe(Filter::new().kind(Kind::Metadata), None);
    let change = EventChange {
        event: Some(event.clone().into()),
        ..Default::default()
    };
    registry.update(change.clone());
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (1, 1));
    view.inner
        .refilter(&[Filter::new().kind(Kind::TextNote).limit(0)]);
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (0, 1));
    registry.update(change);
    assert_eq!(ids(&view), vec![event.id()]);
}

#[tokio::test]
async fn callback_filter_changes_refilter_after_delivery_and_invalidate_completed_work() {
    let source = Source::new();
    let filters = Arc::new(Value::new(vec![Filter::new().kind(Kind::TextNote)]));
    let output = Arc::new(Mutex::new(Vec::new()));
    let callback = {
        let filters = Arc::clone(&filters);
        let output = Arc::clone(&output);
        Arc::new(move |change| {
            output.lock().unwrap().push(change);
            filters
                .set(vec![Filter::new().kind(Kind::Metadata)])
                .unwrap();
        })
    };
    let view = source
        .views
        .0
        .observe(FilterInput::live(filters.live()), None, callback);
    let mut changed = view.filters().changes();
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    source.put(event.clone());
    changed.changed().await.unwrap();
    assert_eq!(
        view.filters().snapshot()[0].kinds,
        Filter::new().kind(Kind::Metadata).kinds
    );
    assert_eq!(
        output.lock().unwrap().as_slice(),
        &[
            ObservationChange::AddedOrUpdated(Arc::clone(event.event())),
            ObservationChange::Removed(event.id())
        ]
    );
    assert_eq!(
        source.views.inner.lock().unwrap().routing.memo_state(),
        (0, 1)
    );
}

#[test]
fn callback_registration_clears_completion_before_the_next_duplicate() {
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
                Filter::new().kind(Kind::TextNote).limit(0),
                None,
                Arc::new(move |change| output.lock().unwrap().push(change)),
            ));
        })
    };
    let first = registry.observe(Filter::new().kind(Kind::TextNote), None, callback);
    let event = record(&Keys::generate(), Kind::TextNote, 1, None);
    source.put(event.clone());
    assert!(output.lock().unwrap().is_empty());
    assert_eq!(registry.inner.lock().unwrap().routing.memo_state(), (0, 1));
    source.put(event.clone());
    assert_eq!(
        output.lock().unwrap().as_slice(),
        &[ObservationChange::AddedOrUpdated(Arc::clone(event.event()))]
    );
    first.close();
    late.lock().unwrap().take().unwrap().close();
}
