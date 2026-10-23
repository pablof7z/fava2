use fava_event_model::{CoordinateState, Event, EventChange, EventRank, EventWithRelays};
use fava_event_store::*;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{
    Coordinate, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, Tag, Timestamp,
};
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone)]
struct Gated {
    backend: SqliteStoreBackend,
    entered: mpsc::SyncSender<()>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
    applied: mpsc::SyncSender<()>,
}
impl Gated {
    fn gate(&self) {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
    }
}
impl StoreBackend for Gated {
    type Error = fava_event_store_sqlite::SqliteStoreError;
    fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
        self.gate();
        self.backend.write(change)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) -> Result<(), Self::Error> {
        self.gate();
        self.backend.stop(stopped, restored)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn read(&self, f: &[Filter]) -> Result<Vec<EventWithRelays>, Self::Error> {
        self.backend.read(f)
    }
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        self.backend.latest(coordinate)
    }
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        self.backend.is_deleted(id, author)
    }
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        self.backend.contains(id)
    }
}

fn gated(
    capacity: usize,
) -> (
    SqliteStoreBackend,
    EventStore<Gated>,
    mpsc::Receiver<()>,
    mpsc::SyncSender<()>,
    mpsc::Receiver<()>,
) {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(capacity);
    let (permit, release) = mpsc::sync_channel(capacity);
    let (applied, done) = mpsc::sync_channel(capacity);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    (backend, store, started, permit, done)
}

fn signed(keys: &Keys, kind: Kind, at: u64, tags: Vec<Tag>) -> EventWithRelays {
    let event: Event = EventBuilder::new(kind, "x")
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(keys)
        .unwrap()
        .into();
    EventWithRelays {
        event: Arc::new(event),
        relays: Default::default(),
    }
}

fn change(event: &EventWithRelays) -> EventChange {
    EventChange {
        event: Some(event.clone()),
        ..Default::default()
    }
}

#[test]
fn unflushed_event_rank_and_deletion_are_readable_without_waiting_for_writer() {
    let (backend, store, started, permit, done) = gated(4);
    let keys = Keys::generate();
    let record = signed(&keys, Kind::Metadata, 1, vec![]);
    let coordinate = record.event.coordinate().unwrap();
    let deleter = signed(&keys, Kind::EventDeletion, 2, vec![Tag::event(record.id())]);
    store.write(&change(&record));
    store.write(&change(&deleter));
    started.recv().unwrap();
    assert!(!backend.contains(&record.id()).unwrap());
    assert_eq!(
        store.query(&[Filter::new().id(record.id())]),
        vec![record.clone()]
    );
    assert_eq!(
        store.latest(&coordinate).unwrap().latest.unwrap().id,
        record.id()
    );
    assert_eq!(
        store.is_deleted(&record.id(), &record.event.pubkey),
        Some(true)
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert!(backend.contains(&record.id()).unwrap());
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[test]
fn ephemeral_records_are_never_flushed_even_after_a_later_write_is_applied() {
    let (backend, store, started, permit, done) = gated(1);

    let ephemeral = signed(&Keys::generate(), Kind::Custom(20001), 1, vec![]);
    store.write(&change(&ephemeral));
    assert!(store.query(&[Filter::new().id(ephemeral.id())]).is_empty());

    let ordinary = signed(&Keys::generate(), Kind::TextNote, 1, vec![]);
    store.write(&change(&ordinary));

    // The gate only fires for a write that actually reaches the backend, so this is the
    // ordinary write. The single writer thread drains its channel in order, so by the time
    // this later write has been applied, an earlier ephemeral write (if it had reached the
    // channel at all) would already have been handled too.
    started.recv().unwrap();
    permit.send(()).unwrap();
    done.recv().unwrap();

    assert!(!backend.contains(&ephemeral.id()).unwrap());
    assert!(backend.contains(&ordinary.id()).unwrap());
}

#[test]
fn relays_accumulate_and_a_signed_copy_wins_across_unflushed_writes() {
    let (_backend, store, _started, permit, done) = gated(4);
    let keys = Keys::generate();
    let full = signed(&keys, Kind::TextNote, 1, vec![]);
    let unsigned = EventWithRelays {
        event: Arc::new(Event {
            sig: None,
            ..(*full.event).clone()
        }),
        relays: ["wss://one.example".parse().unwrap()].into(),
    };
    let shown = EventWithRelays {
        relays: ["wss://two.example".parse().unwrap()].into(),
        ..full.clone()
    };
    store.write(&change(&unsigned));
    store.write(&change(&shown));
    let held = store.query(&[Filter::new().id(full.id())]);
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].event.sig, full.event.sig);
    assert_eq!(held[0].relays.len(), 2);
    permit.send(()).unwrap();
    done.recv().unwrap();
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[test]
fn older_write_completion_keeps_newer_pending_event_rank_and_deletion() {
    let (backend, store, started, permit, done) = gated(4);
    let keys = Keys::generate();
    let first = signed(&keys, Kind::Metadata, 1, vec![]);
    let second = signed(&keys, Kind::Metadata, 2, vec![]);
    let deleter = signed(&keys, Kind::EventDeletion, 3, vec![Tag::event(first.id())]);
    let coordinate = first.event.coordinate().unwrap();
    store.write(&change(&first));
    started.recv().unwrap();
    store.write(&change(&second));
    store.write(&EventChange {
        event: Some(deleter),
        deletes: vec![first.id()],
        ..Default::default()
    });
    permit.send(()).unwrap();
    done.recv().unwrap();
    // Entering the second physical write proves completion of the first logical overlay.
    started.recv().unwrap();
    assert_eq!(
        backend.latest(&coordinate).unwrap().latest.unwrap().id,
        first.id()
    );
    assert_eq!(
        store.latest(&coordinate).unwrap().latest.unwrap().id,
        second.id()
    );
    assert_eq!(
        store.query(&[Filter::new().kind(Kind::Metadata)]),
        vec![second]
    );
    assert_eq!(
        store.is_deleted(&first.id(), &keys.public_key()),
        Some(true)
    );
    for _ in 0..2 {
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
}

#[test]
fn queries_serve_current_versions_to_broad_filters_and_exact_versions_to_ids() {
    let keys = Keys::generate();
    let build = |kind: Kind, at: u64| signed(&keys, kind, at, vec![]);
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (build(Kind::Metadata, 1), build(Kind::Metadata, 2));
    let (note1, note2) = (build(Kind::TextNote, 3), build(Kind::TextNote, 4));
    for event in [&v1, &v2, &note1, &note2] {
        store.write(&change(event));
    }
    let profiles = Filter::new().kind(Kind::Metadata);
    assert_eq!(
        store.query(std::slice::from_ref(&profiles)),
        vec![v2.clone()]
    );
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1.clone()]);
    // Newest first, each filter's limit applied, filters unioned.
    assert_eq!(
        store.query(&[
            Filter::new().kind(Kind::TextNote).limit(1),
            profiles.clone()
        ]),
        vec![note2, v2.clone()]
    );
    // The current version is removed: nothing is current, the older version stays readable by ID.
    store.write(&EventChange {
        deletes: vec![v2.id()],
        ..Default::default()
    });
    assert!(store.query(&[profiles]).is_empty());
    assert!(store.query(&[Filter::new().id(v2.id())]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[test]
fn a_superseded_write_leaves_the_pointer_on_the_newer_version() {
    let keys = Keys::generate();
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let old = signed(&keys, Kind::Metadata, 1, vec![]);
    let new = signed(&keys, Kind::Metadata, 2, vec![]);
    let coordinate = new.event.coordinate().unwrap();
    store.write(&change(&new));
    store.write(&EventChange {
        event: Some(old.clone()),
        superseded: true,
        ..Default::default()
    });
    assert_eq!(
        store.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&new.event))
    );
    assert_eq!(
        store.query(&[Filter::new().kind(Kind::Metadata)]),
        vec![new]
    );
    assert_eq!(store.query(&[Filter::new().id(old.id())]), vec![old]);
}

#[test]
fn broad_queries_hide_versions_at_or_before_the_deletion_cutoff_even_without_a_pointer() {
    let keys = Keys::generate();
    let build = |at: u64| signed(&keys, Kind::Metadata, at, vec![]);
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2, v3) = (build(1), build(3), build(5));
    let coordinate = v1.event.coordinate().unwrap();
    // v1, v2 stored; a coordinate deletion at 4 removes v2 and leaves v1's row.
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.write(&EventChange {
        event: Some(signed(
            &keys,
            Kind::EventDeletion,
            4,
            vec![Tag::coordinate(coordinate.clone(), None)],
        )),
        deletes: vec![v2.id()],
        ..Default::default()
    });
    // v3 is published and stopped unconfirmed: v1 is under the cutoff, so the pointer is cleared.
    store.write(&change(&v3));
    store.stop(&v3.event, None);
    let profiles = Filter::new().kind(Kind::Metadata);
    assert!(store.query(&[profiles]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[test]
fn unflushed_stop_moves_the_pointer_back_and_unmarks_before_the_writer_runs() {
    let (backend, store, _started, permit, done) = gated(8);
    let keys = Keys::generate();
    let (v1, v2) = (
        signed(&keys, Kind::Metadata, 1, vec![]),
        signed(&keys, Kind::Metadata, 2, vec![]),
    );
    let coordinate = v1.event.coordinate().unwrap();
    let deleter = signed(
        &keys,
        Kind::EventDeletion,
        5,
        vec![
            Tag::event(v1.id()),
            Tag::coordinate(coordinate.clone(), None),
        ],
    );
    for event in [&v1, &v2, &deleter] {
        store.write(&change(event));
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
    assert_eq!(store.is_deleted(&v1.id(), &keys.public_key()), Some(true));
    // The stops are unflushed: the writer is blocked on them.
    store.stop(&deleter.event, None);
    store.stop(&v2.event, Some(&v1));
    let state = store.latest(&coordinate).unwrap();
    assert_eq!(state.latest, Some(EventRank::of(&v1.event)));
    assert_eq!(state.deleted_before, None);
    assert_eq!(store.is_deleted(&v1.id(), &keys.public_key()), Some(false));
    assert_eq!(store.versions(&coordinate).unwrap(), vec![v1.clone()]);
    for _ in 0..2 {
        permit.send(()).unwrap();
        done.recv().unwrap();
    }
    assert_eq!(
        backend.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&v1.event))
    );
    assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
    assert!(!backend.is_deleted(&v1.id(), &keys.public_key()).unwrap());
    // Stopping the version the pointer names, with nothing to restore, leaves nothing current.
    store.stop(&v1.event, None);
    assert_eq!(store.latest(&coordinate).unwrap().latest, None);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
}

#[test]
fn stopping_a_version_the_pointer_does_not_name_leaves_the_pointer() {
    let keys = Keys::generate();
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (
        signed(&keys, Kind::Metadata, 1, vec![]),
        signed(&keys, Kind::Metadata, 2, vec![]),
    );
    let coordinate = v1.event.coordinate().unwrap();
    store.write(&change(&v1));
    store.write(&change(&v2));
    store.stop(&v1.event, None);
    assert_eq!(
        store.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(&v2.event))
    );
    assert!(store.query(&[Filter::new().id(v1.id())]).is_empty());
}
