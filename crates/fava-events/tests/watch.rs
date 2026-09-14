use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use fava_event_model::{Delivery, ManualClock, Source};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Change, Events};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp,
};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

struct TestStore {
    store: SqliteEventStore<ManualClock>,
    clock: ManualClock,
    path: PathBuf,
}

impl TestStore {
    fn new(now: u64) -> Self {
        let path = std::env::temp_dir().join(format!(
            "fava-events-watch-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ));
        cleanup(&path);
        let clock = ManualClock::new(Timestamp::from_secs(now));
        let store = SqliteEventStore::create(&path, clock.clone()).unwrap();
        Self { store, clock, path }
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

fn accept(events: &Events<SqliteEventStore<ManualClock>>, event: &Event) {
    events
        .accept(Delivery {
            event: Arc::new(event.clone()),
            source: Source::Local,
        })
        .unwrap();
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
fn newer_relay_list_replaces_the_opening_match() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let monday = at(&alice, Kind::RelayList, 100, "monday", vec![]);
    let tuesday = at(&alice, Kind::RelayList, 200, "tuesday", vec![]);
    accept(&events, &monday);
    let (watch, opening) = events
        .watch(vec![Filter::new().kind(Kind::RelayList)])
        .unwrap();
    assert_eq!(opening.len(), 1);
    assert_eq!(opening[0].event().id, monday.id);

    accept(&events, &tuesday);

    assert_eq!(
        change_ids(&watch.drain()),
        vec![(true, tuesday.id), (false, monday.id)]
    );
}

#[test]
fn older_relay_list_arriving_late_reports_nothing() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let monday = at(&alice, Kind::RelayList, 100, "monday", vec![]);
    let tuesday = at(&alice, Kind::RelayList, 200, "tuesday", vec![]);
    accept(&events, &tuesday);
    let (watch, opening) = events
        .watch(vec![Filter::new().kind(Kind::RelayList)])
        .unwrap();
    assert_eq!(opening[0].event().id, tuesday.id);

    accept(&events, &monday);

    assert!(watch.drain().is_empty());
    assert_eq!(*watch.live().snapshot(), 0);
}

#[test]
fn deletion_reports_the_watched_note_removed() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let note = at(&alice, Kind::TextNote, 100, "hello", vec![]);
    accept(&events, &note);
    let (watch, opening) = events
        .watch(vec![Filter::new().kind(Kind::TextNote)])
        .unwrap();
    assert_eq!(opening.len(), 1);
    let deletion = at(
        &alice,
        Kind::EventDeletion,
        101,
        "",
        vec![Tag::event(note.id)],
    );

    accept(&events, &deletion);

    assert_eq!(change_ids(&watch.drain()), vec![(false, note.id)]);
}

#[test]
fn opening_while_notes_arrive_loses_no_event() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let bob = Keys::generate();
    let notes: Vec<_> = (0..200)
        .map(|index| at(&bob, Kind::TextNote, index, &index.to_string(), vec![]))
        .collect();
    let writer = {
        let events = events.clone();
        let notes = notes.clone();
        std::thread::spawn(move || {
            for note in notes {
                accept(&events, &note);
            }
        })
    };
    let watches: Vec<_> = (0..40)
        .map(|_| {
            std::thread::yield_now();
            events
                .watch(vec![
                    Filter::new().author(bob.public_key()).kind(Kind::TextNote),
                ])
                .unwrap()
        })
        .collect();
    writer.join().unwrap();

    let expected: BTreeSet<_> = notes.iter().map(|note| note.id).collect();
    for (watch, opening) in watches {
        let mut held: BTreeSet<_> = opening
            .into_iter()
            .map(|record| record.event().id)
            .collect();
        for change in watch.drain() {
            match change {
                Change::Added(record) => {
                    held.insert(record.event().id);
                }
                Change::Removed(id) => {
                    held.remove(&id);
                }
            }
        }
        assert_eq!(held, expected);
    }
}

#[test]
fn expiry_changes_later_openings_but_does_not_queue_a_removal() {
    let test = TestStore::new(50);
    let events = Events::new(test.store.clone());
    let note = at(
        &Keys::generate(),
        Kind::TextNote,
        40,
        "brief",
        vec![Tag::expiration(Timestamp::from_secs(100))],
    );
    accept(&events, &note);
    let (watch, opening) = events
        .watch(vec![Filter::new().kind(Kind::TextNote)])
        .unwrap();
    assert_eq!(opening.len(), 1);

    test.clock.set(Timestamp::from_secs(101));

    assert!(watch.drain().is_empty());
    let (_, later) = events
        .watch(vec![Filter::new().kind(Kind::TextNote)])
        .unwrap();
    assert!(later.is_empty());
}

#[tokio::test]
async fn live_wakes_for_queued_changes_and_closes_on_shutdown() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let (watch, _) = events.watch(vec![Filter::new()]).unwrap();
    let mut changes = watch.live().changes();
    let note = at(&Keys::generate(), Kind::TextNote, 100, "hello", vec![]);

    accept(&events, &note);
    changes.changed().await.unwrap();
    assert_eq!(*watch.live().snapshot(), 1);

    events.shutdown();
    assert!(watch.live().is_closed());
}
