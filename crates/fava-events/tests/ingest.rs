use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fava_event_model::{Delivery, ManualClock, Source};
use fava_event_store::EventStore;
use fava_event_store_sqlite::{SqliteEventStore, SqliteEventStoreError};
use fava_events::{AcceptError, Change, Events};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, RelayUrl, Signature, Tag,
    Timestamp,
};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

struct TestStore {
    store: SqliteEventStore<ManualClock>,
    path: PathBuf,
}

impl TestStore {
    fn new(now: u64) -> Self {
        let path = std::env::temp_dir().join(format!(
            "fava-events-ingest-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        let store =
            SqliteEventStore::create(&path, ManualClock::new(Timestamp::from_secs(now))).unwrap();
        Self { store, path }
    }
}

impl Drop for TestStore {
    fn drop(&mut self) {
        cleanup(&self.path);
    }
}

fn cleanup(path: &Path) {
    let _ = fs::remove_file(path);
    for suffix in ["-wal", "-shm"] {
        let mut value = OsString::from(path.as_os_str());
        value.push(suffix);
        let _ = fs::remove_file(PathBuf::from(value));
    }
}

fn at(keys: &Keys, kind: Kind, time: u64, content: &str, tags: Vec<Tag>) -> Event {
    EventBuilder::new(kind, content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(time))
        .finalize(keys)
        .unwrap()
}

fn relay(index: usize) -> Source {
    Source::Relay(RelayUrl::parse(&format!("wss://r{index}.example")).unwrap())
}

fn delivery(event: &Event, source: Source) -> Delivery {
    Delivery {
        event: Arc::new(event.clone()),
        source,
        searches: Default::default(),
    }
}

fn accept_one(
    owner: &Events<SqliteEventStore<ManualClock>>,
    delivery: Delivery,
) -> Result<(), AcceptError<SqliteEventStoreError>> {
    owner.accept(&[delivery]).into_iter().next().unwrap()
}

fn invalid_signature(event: &Event) -> Event {
    Event::new(
        event.id,
        event.pubkey,
        event.created_at,
        event.kind,
        event.tags.clone(),
        event.content.clone(),
        Signature::from_byte_array([0; 64]),
    )
}

fn invalid_id(event: &Event) -> Event {
    Event::new(
        EventId::from_byte_array([1; 32]),
        event.pubkey,
        event.created_at,
        event.kind,
        event.tags.clone(),
        event.content.clone(),
        event.sig,
    )
}

fn change_ids(changes: &[Change]) -> Vec<(bool, EventId)> {
    changes
        .iter()
        .map(|change| match change {
            Change::Added(record) => (true, record.event().id),
            Change::Removed(id) => (false, *id),
        })
        .collect()
}

#[test]
fn same_note_from_five_relays_is_verified_and_streamed_once() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let note = at(&Keys::generate(), Kind::TextNote, 10, "hello", vec![]);
    let forged_copy = invalid_signature(&note);
    let (watch, opening) = events.watch(vec![Filter::new().id(note.id)]).unwrap();
    assert!(opening.is_empty());

    accept_one(&events, delivery(&note, relay(1))).unwrap();
    for index in 2..=5 {
        accept_one(&events, delivery(&forged_copy, relay(index))).unwrap();
    }

    assert_eq!(change_ids(&watch.drain()), vec![(true, note.id)]);
    let stored = test
        .store
        .query(&[Filter::new().id(note.id)], None)
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].sources().len(), 5);
}

#[test]
fn forged_signature_is_refused_without_storage_or_streaming() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let note = at(&Keys::generate(), Kind::TextNote, 10, "hello", vec![]);
    let forged = invalid_signature(&note);
    let (watch, _) = events.watch(vec![Filter::new()]).unwrap();

    assert!(matches!(
        accept_one(&events, delivery(&forged, Source::Local)),
        Err(AcceptError::BadSignature)
    ));
    assert!(test.store.query(&[Filter::new()], None).unwrap().is_empty());
    assert!(watch.drain().is_empty());
}

#[test]
fn bad_id_is_refused_without_storage_or_streaming() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let note = at(&Keys::generate(), Kind::TextNote, 10, "hello", vec![]);
    let bad = invalid_id(&note);
    let (watch, _) = events.watch(vec![Filter::new()]).unwrap();

    assert!(matches!(
        accept_one(&events, delivery(&bad, Source::Local)),
        Err(AcceptError::BadId)
    ));
    assert!(test.store.query(&[Filter::new()], None).unwrap().is_empty());
    assert!(watch.drain().is_empty());
}

#[test]
fn newer_profile_streams_added_then_removes_old_profile() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let old = at(&alice, Kind::Metadata, 1, "old", vec![]);
    let new = at(&alice, Kind::Metadata, 5, "new", vec![]);
    accept_one(&events, delivery(&old, Source::Local)).unwrap();
    let (watch, opening) = events
        .watch(vec![
            Filter::new()
                .author(alice.public_key())
                .kind(Kind::Metadata),
        ])
        .unwrap();
    assert_eq!(opening[0].event().id, old.id);

    accept_one(&events, delivery(&new, Source::Local)).unwrap();

    assert_eq!(
        change_ids(&watch.drain()),
        vec![(true, new.id), (false, old.id)]
    );
}

#[test]
fn equal_timestamp_coordinate_uses_the_lowest_id_as_newer() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let left = at(&alice, Kind::Metadata, 5, "left", vec![]);
    let right = at(&alice, Kind::Metadata, 5, "right", vec![]);
    let (winner, loser) = if left.id < right.id {
        (&left, &right)
    } else {
        (&right, &left)
    };
    accept_one(&events, delivery(loser, Source::Local)).unwrap();
    let (watch, _) = events
        .watch(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();

    accept_one(&events, delivery(winner, Source::Local)).unwrap();

    assert_eq!(
        change_ids(&watch.drain()),
        vec![(true, winner.id), (false, loser.id)]
    );
}

#[test]
fn new_list_that_no_longer_matches_removes_only_the_old_list() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let dave = Keys::generate();
    let old = at(
        &alice,
        Kind::ContactList,
        1,
        "old",
        vec![Tag::public_key(dave.public_key())],
    );
    let new = at(&alice, Kind::ContactList, 5, "new", vec![]);
    accept_one(&events, delivery(&old, Source::Local)).unwrap();
    let (watch, opening) = events
        .watch(vec![
            Filter::new()
                .kind(Kind::ContactList)
                .pubkey(dave.public_key()),
        ])
        .unwrap();
    assert_eq!(opening.len(), 1);

    accept_one(&events, delivery(&new, Source::Local)).unwrap();

    assert_eq!(change_ids(&watch.drain()), vec![(false, old.id)]);
}

#[test]
fn older_profile_arriving_late_is_not_verified_saved_or_streamed() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let old = at(&alice, Kind::Metadata, 1, "old", vec![]);
    let new = at(&alice, Kind::Metadata, 5, "new", vec![]);
    accept_one(&events, delivery(&new, Source::Local)).unwrap();
    let (watch, _) = events
        .watch(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();

    accept_one(&events, delivery(&invalid_signature(&old), Source::Local)).unwrap();

    assert!(watch.drain().is_empty());
    let stored = test
        .store
        .query(&[Filter::new().kind(Kind::Metadata)], None)
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].event().id, new.id);
}

#[test]
fn coordinate_not_in_memory_is_loaded_from_the_store() {
    let test = TestStore::new(1_000);
    let alice = Keys::generate();
    let old = at(&alice, Kind::Metadata, 1, "old", vec![]);
    let new = at(&alice, Kind::Metadata, 5, "new", vec![]);
    test.store.save(&[delivery(&new, Source::Local)]).unwrap();
    let events = Events::new(test.store.clone());
    let (watch, _) = events
        .watch(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();

    accept_one(&events, delivery(&invalid_signature(&old), Source::Local)).unwrap();

    assert!(watch.drain().is_empty());
    assert!(!test.store.has_event_id(&old.id).unwrap());
    assert!(test.store.has_event_id(&new.id).unwrap());
}

#[test]
fn two_versions_from_two_relays_store_only_tuesday_in_200_races() {
    let alice = Keys::generate();
    let monday = at(&alice, Kind::Metadata, 10, "monday", vec![]);
    let tuesday = at(&alice, Kind::Metadata, 20, "tuesday", vec![]);
    for _ in 0..200 {
        let test = TestStore::new(1_000);
        let events = Events::new(test.store.clone());
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let monday_thread = {
            let events = events.clone();
            let barrier = Arc::clone(&barrier);
            let monday = monday.clone();
            std::thread::spawn(move || {
                barrier.wait();
                accept_one(&events, delivery(&monday, relay(1))).unwrap();
            })
        };
        let tuesday_thread = {
            let events = events.clone();
            let barrier = Arc::clone(&barrier);
            let tuesday = tuesday.clone();
            std::thread::spawn(move || {
                barrier.wait();
                accept_one(&events, delivery(&tuesday, relay(2))).unwrap();
            })
        };
        barrier.wait();
        monday_thread.join().unwrap();
        tuesday_thread.join().unwrap();

        let stored = test
            .store
            .query(&[Filter::new().kind(Kind::Metadata)], None)
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].event().id, tuesday.id);
    }
}

#[test]
fn deleting_a_note_streams_its_removal() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let note = at(&alice, Kind::TextNote, 2, "note", vec![]);
    accept_one(&events, delivery(&note, Source::Local)).unwrap();
    let (watch, _) = events
        .watch(vec![
            Filter::new()
                .author(alice.public_key())
                .kind(Kind::TextNote),
        ])
        .unwrap();
    let deletion = at(
        &alice,
        Kind::EventDeletion,
        3,
        "",
        vec![Tag::event(note.id)],
    );

    accept_one(&events, delivery(&deletion, Source::Local)).unwrap();

    assert_eq!(change_ids(&watch.drain()), vec![(false, note.id)]);
}

#[test]
fn address_deletion_removes_same_author_versions_at_or_before_it() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let kind = Kind::Custom(30_023);
    let post = at(&alice, kind, 2, "post", vec![Tag::identifier("one")]);
    accept_one(&events, delivery(&post, Source::Local)).unwrap();
    let (watch, _) = events.watch(vec![Filter::new().kind(kind)]).unwrap();
    let deletion = at(
        &alice,
        Kind::EventDeletion,
        3,
        "",
        vec![Tag::coordinate(post.coordinate().unwrap(), None)],
    );

    accept_one(&events, delivery(&deletion, Source::Local)).unwrap();

    assert_eq!(change_ids(&watch.drain()), vec![(false, post.id)]);
}

#[test]
fn someone_elses_deletion_does_not_remove_alices_note() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let mallory = Keys::generate();
    let note = at(&alice, Kind::TextNote, 2, "note", vec![]);
    accept_one(&events, delivery(&note, Source::Local)).unwrap();
    let (watch, _) = events.watch(vec![Filter::new().id(note.id)]).unwrap();
    let deletion = at(
        &mallory,
        Kind::EventDeletion,
        3,
        "",
        vec![Tag::event(note.id)],
    );

    accept_one(&events, delivery(&deletion, Source::Local)).unwrap();

    assert!(watch.drain().is_empty());
    assert!(test.store.has_event_id(&note.id).unwrap());
}

#[test]
fn new_note_is_saved_then_streamed_to_every_matching_observer() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let note = at(&alice, Kind::TextNote, 6, "note", vec![]);
    let (alice_watch, _) = events
        .watch(vec![
            Filter::new()
                .author(alice.public_key())
                .kind(Kind::TextNote),
        ])
        .unwrap();
    let (kind_watch, _) = events
        .watch(vec![Filter::new().kind(Kind::TextNote)])
        .unwrap();

    accept_one(&events, delivery(&note, Source::Local)).unwrap();

    assert!(test.store.has_event_id(&note.id).unwrap());
    assert_eq!(change_ids(&alice_watch.drain()), vec![(true, note.id)]);
    assert_eq!(change_ids(&kind_watch.drain()), vec![(true, note.id)]);
}

#[test]
fn typing_indicator_from_three_relays_streams_once_and_is_never_saved() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let indicator = at(&Keys::generate(), Kind::Custom(20_001), 6, "typing", vec![]);
    let (watch, _) = events
        .watch(vec![Filter::new().kind(Kind::Custom(20_001))])
        .unwrap();

    for index in 1..=3 {
        accept_one(&events, delivery(&indicator, relay(index))).unwrap();
    }

    assert_eq!(change_ids(&watch.drain()), vec![(true, indicator.id)]);
    assert!(!test.store.has_event_id(&indicator.id).unwrap());
    assert!(
        test.store
            .query(&[Filter::new().id(indicator.id)], None)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn two_observers_release_profile_changes_after_drain() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let profile = at(&Keys::generate(), Kind::Metadata, 5, "profile", vec![]);
    let (left, _) = events
        .watch(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();
    let (right, _) = events
        .watch(vec![Filter::new().kind(Kind::Metadata)])
        .unwrap();

    accept_one(&events, delivery(&profile, Source::Local)).unwrap();

    assert_eq!(change_ids(&left.drain()), vec![(true, profile.id)]);
    assert_eq!(change_ids(&right.drain()), vec![(true, profile.id)]);
    assert!(left.drain().is_empty());
    assert!(right.drain().is_empty());
}

#[test]
fn shutdown_closes_admission() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let note = at(&Keys::generate(), Kind::TextNote, 6, "note", vec![]);
    events.shutdown();

    assert!(matches!(
        accept_one(&events, delivery(&note, Source::Local)),
        Err(AcceptError::Closed)
    ));
}

#[test]
fn stream_records_only_the_source_of_this_ingest() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let note = at(&Keys::generate(), Kind::TextNote, 6, "note", vec![]);
    let expected = relay(1);
    let (watch, _) = events.watch(vec![Filter::new().id(note.id)]).unwrap();

    accept_one(&events, delivery(&note, expected.clone())).unwrap();

    let changes = watch.drain();
    let Change::Added(record) = &changes[0] else {
        panic!("expected an added event");
    };
    assert_eq!(record.sources(), &BTreeSet::from([expected]));
}
