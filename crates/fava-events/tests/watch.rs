use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use fava_event_model::{EventRecord, ManualClock, Source, VerifiedEvent};
use fava_event_store::{EventStore, EventStoreError};
use fava_event_store_sqlite::SqliteEventStore;
use fava_events::{Change, Events, WatchOptions};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp,
};

static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
enum QueryError {
    Forced,
}

impl fmt::Display for QueryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Forced => formatter.write_str("forced query failure"),
        }
    }
}

impl std::error::Error for QueryError {}

#[derive(Clone)]
struct QueryStore {
    inner: SqliteEventStore<ManualClock>,
    fail_next: Arc<AtomicBool>,
    queries: Arc<Mutex<Vec<Vec<Filter>>>>,
}

impl QueryStore {
    fn new(inner: SqliteEventStore<ManualClock>) -> Self {
        Self {
            inner,
            fail_next: Arc::new(AtomicBool::new(false)),
            queries: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl EventStore for QueryStore {
    fn has_event_id(&self, id: &EventId) -> Result<bool, EventStoreError> {
        self.inner.has_event_id(id)
    }

    fn save(&self, events: &[VerifiedEvent], source: &Source) -> Result<(), EventStoreError> {
        self.inner.save(events, source)
    }

    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, EventStoreError> {
        self.queries.lock().unwrap().push(filters.to_vec());
        if self.fail_next.swap(false, Ordering::Relaxed) {
            return Err(EventStoreError::new(QueryError::Forced));
        }
        self.inner.query(filters, sources)
    }

    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, EventStoreError> {
        self.inner.count(filters, sources)
    }
}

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

fn accept(events: &Events, event: &Event) {
    events
        .accept([event.clone()], Source::Local)
        .into_iter()
        .next()
        .unwrap()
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
fn history_disabled_skips_opening_and_refilter_queries_but_observes_future_events() {
    let test = TestStore::new(1_000);
    let store = QueryStore::new(test.store.clone());
    let events = Events::new(store.clone());
    let alice = Keys::generate();
    let old = at(&alice, Kind::TextNote, 10, "old", vec![]);
    accept(&events, &old);
    store.queries.lock().unwrap().clear();

    let (watch, opening) = events
        .watch_with_options(
            vec![Filter::new().kind(Kind::TextNote)],
            WatchOptions {
                include_history: false,
            },
        )
        .unwrap();
    assert!(opening.is_empty());
    assert!(watch.drain().current.is_empty());
    assert!(store.queries.lock().unwrap().is_empty());

    watch
        .refilter(vec![Filter::new().author(alice.public_key())])
        .unwrap();
    assert!(store.queries.lock().unwrap().is_empty());

    let future = at(&alice, Kind::TextNote, 20, "future", vec![]);
    accept(&events, &future);
    assert_eq!(change_ids(&watch.drain()), vec![(true, future.id)]);
}

fn stored(events: &Events, event: &Event) -> bool {
    !events
        .watch(vec![Filter::new().id(event.id)])
        .unwrap()
        .1
        .is_empty()
}

fn cache_off() -> WatchOptions {
    WatchOptions {
        include_history: false,
    }
}

#[test]
fn event_only_cache_off_watches_match_is_not_saved_but_is_delivered() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let (watch, _) = events
        .watch_with_options(vec![Filter::new().kind(Kind::TextNote)], cache_off())
        .unwrap();
    let note = at(&alice, Kind::TextNote, 20, "note", vec![]);
    accept(&events, &note);
    assert_eq!(change_ids(&watch.drain()), vec![(true, note.id)]);
    assert!(!stored(&events, &note));
}

#[test]
fn event_a_cache_on_watch_also_matches_is_saved() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let (_off, _) = events
        .watch_with_options(vec![Filter::new().kind(Kind::TextNote)], cache_off())
        .unwrap();
    let (_on, _) = events
        .watch(vec![Filter::new().author(alice.public_key())])
        .unwrap();
    let note = at(&alice, Kind::TextNote, 20, "note", vec![]);
    accept(&events, &note);
    assert!(stored(&events, &note));
}

#[test]
fn event_no_watch_matches_is_saved() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let (_off, _) = events
        .watch_with_options(vec![Filter::new().kind(Kind::Metadata)], cache_off())
        .unwrap();
    let note = at(&alice, Kind::TextNote, 20, "note", vec![]);
    accept(&events, &note);
    assert!(stored(&events, &note));
}

#[test]
fn cache_off_replacement_and_deletion_are_delivered_but_not_saved() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let alice = Keys::generate();
    let (watch, _) = events
        .watch_with_options(vec![Filter::new().author(alice.public_key())], cache_off())
        .unwrap();
    let monday = at(&alice, Kind::RelayList, 100, "monday", vec![]);
    let tuesday = at(&alice, Kind::RelayList, 200, "tuesday", vec![]);
    accept(&events, &monday);
    accept(&events, &tuesday);
    assert_eq!(change_ids(&watch.drain()), vec![(true, tuesday.id)]);
    assert!(!stored(&events, &monday));
    assert!(!stored(&events, &tuesday));

    let note = at(&alice, Kind::TextNote, 300, "note", vec![]);
    accept(&events, &note);
    watch.drain();
    let deletion = at(
        &alice,
        Kind::EventDeletion,
        400,
        "",
        vec![Tag::event(note.id)],
    );
    accept(&events, &deletion);
    assert_eq!(
        change_ids(&watch.drain()),
        vec![(true, deletion.id), (false, note.id)]
    );
    assert!(!stored(&events, &deletion));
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

#[test]
fn growing_authors_with_limit_keeps_old_and_adds_new_authors_limit() {
    let test = TestStore::new(10_000);
    let store = QueryStore::new(test.store.clone());
    let events = Events::new(store.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    for index in 0..30 {
        let event = at(&alice, Kind::TextNote, index + 1, "alice", vec![]);
        events.accept([event], Source::Local)[0].as_ref().unwrap();
        let event = at(&bob, Kind::TextNote, index + 101, "bob", vec![]);
        events.accept([event], Source::Local)[0].as_ref().unwrap();
    }
    let filter = Filter::new()
        .kind(Kind::TextNote)
        .author(alice.public_key())
        .limit(20);
    let (watch, opening) = events.watch(vec![filter]).unwrap();
    assert_eq!(opening.len(), 20);
    let held: BTreeSet<_> = opening.iter().map(|record| record.event().id).collect();
    store.queries.lock().unwrap().clear();

    watch
        .refilter(vec![
            Filter::new()
                .kind(Kind::TextNote)
                .authors([alice.public_key(), bob.public_key()])
                .limit(20),
        ])
        .unwrap();

    let queries = store.queries.lock().unwrap();
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0].len(), 1);
    assert_eq!(
        queries[0][0].authors,
        Some(BTreeSet::from([bob.public_key()]))
    );
    assert_eq!(queries[0][0].limit, Some(20));
    let current = watch.drain().current;
    assert_eq!(current.len(), 40);
    assert!(held.iter().all(|id| current.contains_key(id)));
}

#[test]
fn narrowing_and_empty_watch_make_no_query() {
    let test = TestStore::new(1_000);
    let store = QueryStore::new(test.store.clone());
    let events = Events::new(store.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    let alice_note = at(&alice, Kind::TextNote, 1, "alice", vec![]);
    let bob_note = at(&bob, Kind::TextNote, 2, "bob", vec![]);
    events
        .accept([alice_note.clone(), bob_note], Source::Local)
        .into_iter()
        .for_each(|result| result.unwrap());
    let (watch, _) = events
        .watch(vec![
            Filter::new().authors([alice.public_key(), bob.public_key()]),
        ])
        .unwrap();
    store.fail_next.store(true, Ordering::Relaxed);
    watch
        .refilter(vec![Filter::new().author(alice.public_key())])
        .unwrap();
    assert_eq!(
        watch
            .drain()
            .current
            .keys()
            .copied()
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([alice_note.id])
    );
    assert!(store.fail_next.load(Ordering::Relaxed));

    let failing = QueryStore::new(test.store.clone());
    failing.fail_next.store(true, Ordering::Relaxed);
    let empty_events = Events::new(failing.clone());
    let (empty, opening) = empty_events.watch(vec![]).unwrap();
    assert!(opening.is_empty());
    assert!(empty.drain().current.is_empty());
    assert!(failing.fail_next.load(Ordering::Relaxed));
}

#[test]
fn two_hundred_refilters_equal_fresh_watches() {
    let test = TestStore::new(10_000);
    let events = Events::new(test.store.clone());
    let authors: Vec<_> = (0..20).map(|_| Keys::generate()).collect();
    for (author, keys) in authors.iter().enumerate() {
        for index in 0..3 {
            let event = at(
                keys,
                Kind::TextNote,
                (author * 10 + index + 1) as u64,
                "note",
                vec![],
            );
            events.accept([event], Source::Local)[0].as_ref().unwrap();
        }
    }
    let (watch, _) = events
        .watch(vec![Filter::new().kind(Kind::TextNote)])
        .unwrap();
    for step in 0..200 {
        let width = step % authors.len() + 1;
        let filters = vec![
            Filter::new()
                .kind(Kind::TextNote)
                .authors(authors.iter().take(width).map(Keys::public_key)),
        ];
        watch.refilter(filters.clone()).unwrap();
        let (fresh, _) = events.watch(filters).unwrap();
        assert_eq!(watch.drain().current, fresh.drain().current);
    }
}

#[test]
fn failed_refilter_keeps_old_filters_and_receives_matching_note() {
    let test = TestStore::new(1_000);
    let store = QueryStore::new(test.store.clone());
    let events = Events::new(store.clone());
    let alice = Keys::generate();
    let bob = Keys::generate();
    let (watch, _) = events
        .watch(vec![Filter::new().author(alice.public_key())])
        .unwrap();
    store.fail_next.store(true, Ordering::Relaxed);
    assert!(
        watch
            .refilter(vec![Filter::new().author(bob.public_key())])
            .is_err()
    );
    let event = at(&alice, Kind::TextNote, 10, "still alice", vec![]);
    events.accept([event.clone()], Source::Local)[0]
        .as_ref()
        .unwrap();
    assert_eq!(change_ids(&watch.drain()), vec![(true, event.id)]);
}

#[tokio::test]
async fn dropping_a_watch_after_its_change_wake_does_not_deadlock() {
    let test = TestStore::new(1_000);
    let events = Events::new(test.store.clone());
    let (watch, _) = events.watch(vec![Filter::new()]).unwrap();
    let mut changed = watch.live().changes();
    let event = at(&Keys::generate(), Kind::TextNote, 10, "drop", vec![]);
    let writer = {
        let events = events.clone();
        std::thread::spawn(move || accept(&events, &event))
    };
    changed.changed().await.unwrap();
    drop(watch);
    writer.join().unwrap();
}
