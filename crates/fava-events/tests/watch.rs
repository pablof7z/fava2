//! Watching stored events by filter, on the memory and redb stores.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use fava_event_store_memory::MemoryEventStore;
use fava_event_store_redb::RedbEventStore;
use fava_events::{Change, Events, ManualClock, SystemClock, Watch};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp,
};

fn redb_path() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "fava-events-watch-{}-{}.redb",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ))
}

fn store(name: &str) -> Store {
    match name {
        "memory" => Store::Memory(MemoryEventStore::new()),
        _ => Store::Redb(RedbEventStore::create(redb_path()).unwrap()),
    }
}

enum Store {
    Memory(MemoryEventStore),
    Redb(RedbEventStore),
}

/// Runs `check` against an `Events` over each store.
async fn on_each_store<F, Fut>(clock: impl Fn() -> ManualClock, check: F)
where
    F: Fn(&'static str, Owner) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    for name in ["memory", "redb"] {
        let owner = match store(name) {
            Store::Memory(store) => Owner::Memory(Events::with_clock(store, clock()).unwrap()),
            Store::Redb(store) => Owner::Redb(Events::with_clock(store, clock()).unwrap()),
        };
        check(name, owner).await;
    }
}

enum Owner {
    Memory(Events<MemoryEventStore, ManualClock>),
    Redb(Events<RedbEventStore, ManualClock>),
}

impl Owner {
    fn watch(&self, filters: Vec<Filter>) -> Watch {
        match self {
            Owner::Memory(events) => events.watch(filters).unwrap(),
            Owner::Redb(events) => events.watch(filters).unwrap(),
        }
    }

    fn accept(&self, event: Event) {
        match self {
            Owner::Memory(events) => drop(events.accept(event, None).unwrap()),
            Owner::Redb(events) => drop(events.accept(event, None).unwrap()),
        }
    }
}

fn at(keys: &Keys, kind: Kind, time: u64, content: &str, tags: Vec<Tag>) -> Event {
    EventBuilder::new(kind, content)
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(time))
        .finalize(keys)
        .unwrap()
}

fn ids(changes: &[Change]) -> Vec<(bool, EventId)> {
    changes
        .iter()
        .map(|change| match change {
            Change::Added(record) => (true, record.event().id),
            Change::Removed(id) => (false, *id),
        })
        .collect()
}

fn clock() -> ManualClock {
    ManualClock::new(Timestamp::from_secs(1_000))
}

#[tokio::test]
async fn a_newer_relay_list_replaces_the_old_one() {
    on_each_store(clock, |store, events| async move {
        let alice = Keys::generate();
        let monday = at(&alice, Kind::RelayList, 100, "", vec![]);
        let tuesday = at(&alice, Kind::RelayList, 200, "", vec![]);
        events.accept(monday.clone());
        let watch = events.watch(vec![Filter::new().kind(Kind::RelayList)]);
        assert_eq!(watch.current().len(), 1, "{store}");

        events.accept(tuesday.clone());

        assert_eq!(
            ids(&watch.drain()),
            [(true, tuesday.id), (false, monday.id)],
            "{store}"
        );
    })
    .await;
}

#[tokio::test]
async fn an_older_version_arriving_late_reports_nothing() {
    on_each_store(clock, |store, events| async move {
        let alice = Keys::generate();
        events.accept(at(&alice, Kind::RelayList, 200, "", vec![]));
        let watch = events.watch(vec![Filter::new().kind(Kind::RelayList)]);

        events.accept(at(&alice, Kind::RelayList, 100, "", vec![]));

        assert!(watch.drain().is_empty(), "{store}");
        assert_eq!(*watch.live().snapshot(), 0, "{store}");
    })
    .await;
}

#[tokio::test]
async fn a_deleted_note_is_reported_removed() {
    on_each_store(clock, |store, events| async move {
        let alice = Keys::generate();
        let note = at(&alice, Kind::TextNote, 100, "hello", vec![]);
        events.accept(note.clone());
        let watch = events.watch(vec![Filter::new().kind(Kind::TextNote)]);

        events.accept(at(
            &alice,
            Kind::EventDeletion,
            101,
            "",
            vec![Tag::event(note.id)],
        ));

        assert_eq!(ids(&watch.drain()), [(false, note.id)], "{store}");
    })
    .await;
}

#[tokio::test]
async fn an_expired_note_is_reported_removed() {
    let clock = ManualClock::new(Timestamp::from_secs(50));
    let shared = clock.clone();
    on_each_store(
        move || shared.clone(),
        |store, events| {
            let clock = clock.clone();
            async move {
                clock.set(Timestamp::from_secs(50));
                let note = at(
                    &Keys::generate(),
                    Kind::TextNote,
                    40,
                    "brief",
                    vec![Tag::expiration(Timestamp::from_secs(100))],
                );
                events.accept(note.clone());
                let watch = events.watch(vec![Filter::new().kind(Kind::TextNote)]);
                assert_eq!(watch.current().len(), 1, "{store}");
                let mut changes = watch.changes();

                clock.set(Timestamp::from_secs(150));
                tokio::time::timeout(Duration::from_secs(2), changes.changed())
                    .await
                    .expect("expiry did not reach the watch")
                    .unwrap();

                assert_eq!(ids(&watch.drain()), [(false, note.id)], "{store}");
            }
        },
    )
    .await;
}

#[tokio::test]
async fn limit_applies_to_the_initial_matches_only() {
    on_each_store(clock, |store, events| async move {
        let alice = Keys::generate();
        for time in [100, 200, 300] {
            events.accept(at(&alice, Kind::TextNote, time, &time.to_string(), vec![]));
        }
        let watch = events.watch(vec![Filter::new().kind(Kind::TextNote).limit(2)]);
        assert_eq!(watch.current().len(), 2, "{store}");

        let later = at(&alice, Kind::TextNote, 50, "older but new here", vec![]);
        events.accept(later.clone());

        assert_eq!(ids(&watch.drain()), [(true, later.id)], "{store}");
    })
    .await;
}

#[test]
fn no_change_is_lost_between_creation_and_the_first_drain() {
    let events = Events::<_, SystemClock>::new(MemoryEventStore::new()).unwrap();
    let alice = Keys::generate();
    let notes: Vec<Event> = (0..300)
        .map(|index| {
            at(
                &alice,
                Kind::TextNote,
                100 + index,
                &index.to_string(),
                vec![],
            )
        })
        .collect();
    let writer = {
        let events = events.clone();
        let notes = notes.clone();
        std::thread::spawn(move || {
            for note in notes {
                events.accept(note, None).unwrap();
            }
        })
    };
    let watches: Vec<Watch> = (0..50)
        .map(|_| {
            std::thread::yield_now();
            events
                .watch(vec![Filter::new().kind(Kind::TextNote)])
                .unwrap()
        })
        .collect();
    writer.join().unwrap();

    let all: BTreeSet<EventId> = notes.iter().map(|note| note.id).collect();
    for watch in watches {
        let mut seen: BTreeSet<EventId> = watch
            .current()
            .iter()
            .map(|record| record.event().id)
            .collect();
        for change in watch.drain() {
            let Change::Added(record) = change else {
                panic!("nothing was removed");
            };
            assert!(
                seen.insert(record.event().id),
                "an event was reported twice"
            );
        }
        assert_eq!(seen, all, "a watch missed an event");
    }
}

#[test]
fn watching_reads_only_matching_events() {
    let events = Events::<_, SystemClock>::new(MemoryEventStore::new()).unwrap();
    let alice = Keys::generate();
    let watch = events
        .watch(vec![
            Filter::new()
                .kind(Kind::Metadata)
                .author(alice.public_key()),
        ])
        .unwrap();
    events
        .accept(at(&alice, Kind::TextNote, 1, "not a profile", vec![]), None)
        .unwrap();
    events
        .accept(at(&Keys::generate(), Kind::Metadata, 1, "{}", vec![]), None)
        .unwrap();
    assert!(watch.drain().is_empty());
}

#[test]
fn refiltering_reports_what_the_new_filters_add_and_drop() {
    let events = Events::<_, SystemClock>::new(MemoryEventStore::new()).unwrap();
    let (alice, bob) = (Keys::generate(), Keys::generate());
    let from_alice = at(&alice, Kind::TextNote, 1, "alice", vec![]);
    let from_bob = at(&bob, Kind::TextNote, 2, "bob", vec![]);
    events.accept(from_alice.clone(), None).unwrap();
    events.accept(from_bob.clone(), None).unwrap();
    let watch = events
        .watch(vec![
            Filter::new()
                .kind(Kind::TextNote)
                .author(alice.public_key()),
        ])
        .unwrap();

    watch
        .refilter(vec![
            Filter::new().kind(Kind::TextNote).author(bob.public_key()),
        ])
        .unwrap();

    assert_eq!(
        ids(&watch.drain()),
        [(false, from_alice.id), (true, from_bob.id)]
    );
    let later = at(&alice, Kind::TextNote, 3, "alice again", vec![]);
    events.accept(later, None).unwrap();
    assert!(watch.drain().is_empty(), "the old filters still apply");
}
