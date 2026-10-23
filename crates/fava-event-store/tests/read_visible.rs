use fava_event_model::{CoordinateState, DeletionTarget, Event, EventRank, EventRecord};
use fava_event_store::*;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{
    Coordinate, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey,
};
use std::sync::{Arc, Mutex, mpsc};

#[derive(Clone)]
struct Gated {
    backend: SqliteStoreBackend,
    entered: mpsc::SyncSender<()>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
    applied: mpsc::SyncSender<()>,
}
impl StoreBackend for Gated {
    type Error = fava_event_store_sqlite::SqliteStoreError;
    fn write(&self, update: &CacheWrite) -> Result<(), Self::Error> {
        self.entered.send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        self.backend.write(update)?;
        self.applied.send(()).unwrap();
        Ok(())
    }
    fn read(&self, f: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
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

#[test]
fn unflushed_event_rank_and_deletion_are_readable_without_waiting_for_writer() {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(1);
    let (permit, release) = mpsc::sync_channel(1);
    let (applied, done) = mpsc::sync_channel(1);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    let event: Event = EventBuilder::new(Kind::Metadata, "profile")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    let record = EventRecord::new(Arc::new(event), Default::default());
    let coordinate = record.event().coordinate().unwrap();
    store.write(CacheWrite {
        records: vec![record.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(record.event())))].into(),
        deletions: vec![DeletionTarget::Id {
            id: record.id(),
            author: record.event().pubkey,
        }],
        ..Default::default()
    });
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
        store.is_deleted(&record.id(), &record.event().pubkey),
        Some(true)
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert!(backend.contains(&record.id()).unwrap());
}

#[test]
fn ephemeral_records_are_never_flushed_even_after_a_later_write_is_applied() {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(1);
    let (permit, release) = mpsc::sync_channel(1);
    let (applied, done) = mpsc::sync_channel(1);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });

    let ephemeral_event: Event = EventBuilder::new(Kind::Custom(20001), "ephemeral")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    let ephemeral = EventRecord::new(Arc::new(ephemeral_event), Default::default());
    store.write(CacheWrite {
        records: vec![ephemeral.clone()],
        ..Default::default()
    });
    assert!(store.query(&[Filter::new().id(ephemeral.id())]).is_empty());

    let ordinary_event: Event = EventBuilder::new(Kind::TextNote, "gm")
        .finalize(&Keys::generate())
        .unwrap()
        .into();
    let ordinary = EventRecord::new(Arc::new(ordinary_event), Default::default());
    store.write(CacheWrite {
        records: vec![ordinary.clone()],
        ..Default::default()
    });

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
fn older_write_completion_keeps_newer_pending_event_rank_and_deletion() {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, started) = mpsc::sync_channel(1);
    let (permit, release) = mpsc::sync_channel(1);
    let (applied, done) = mpsc::sync_channel(1);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    let keys = Keys::generate();
    let profile = |at| {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .custom_created_at(nostr::prelude::Timestamp::from_secs(at))
            .finalize(&keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    };
    let first = profile(1);
    let second = profile(2);
    let coordinate = first.event().coordinate().unwrap();
    store.write(CacheWrite {
        records: vec![first.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(first.event())))].into(),
        ..Default::default()
    });
    started.recv().unwrap();
    store.write(CacheWrite {
        records: vec![second.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(second.event())))].into(),
        deletions: vec![DeletionTarget::Id {
            id: first.id(),
            author: keys.public_key(),
        }],
        removed: [first.id()].into(),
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
    assert_eq!(store.query(&[Filter::new()]), vec![second]);
    assert_eq!(
        store.is_deleted(&first.id(), &keys.public_key()),
        Some(true)
    );
    permit.send(()).unwrap();
    done.recv().unwrap();
}

#[test]
fn queries_serve_current_versions_to_broad_filters_and_exact_versions_to_ids() {
    let keys = Keys::generate();
    let build = |kind: Kind, at: u64| {
        let event: Event = EventBuilder::new(kind, "x")
            .custom_created_at(nostr::prelude::Timestamp::from_secs(at))
            .finalize(&keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    };
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2) = (build(Kind::Metadata, 1), build(Kind::Metadata, 2));
    let (note1, note2) = (build(Kind::TextNote, 3), build(Kind::TextNote, 4));
    let coordinate = v1.event().coordinate().unwrap();
    store.write(CacheWrite {
        records: vec![v1.clone(), v2.clone(), note1, note2.clone()],
        latest: [(coordinate, Some(EventRank::of(v2.event())))].into(),
        ..Default::default()
    });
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
    store.write(CacheWrite {
        removed: [v2.id()].into(),
        ..Default::default()
    });
    assert!(store.query(&[profiles]).is_empty());
    assert!(store.query(&[Filter::new().id(v2.id())]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[test]
fn broad_queries_hide_versions_at_or_before_the_deletion_cutoff_even_without_a_pointer() {
    let keys = Keys::generate();
    let build = |at: u64| {
        let event: Event = EventBuilder::new(Kind::Metadata, "x")
            .custom_created_at(nostr::prelude::Timestamp::from_secs(at))
            .finalize(&keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    };
    let store = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
    let (v1, v2, v3) = (build(1), build(3), build(5));
    let coordinate = v1.event().coordinate().unwrap();
    // v1, v2 stored; a coordinate deletion at 4 removes v2 and leaves v1's row.
    store.write(CacheWrite {
        records: vec![v1.clone(), v2.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(v2.event())))].into(),
        ..Default::default()
    });
    store.write(CacheWrite {
        removed: [v2.id()].into(),
        deletions: vec![DeletionTarget::Coordinate {
            coordinate: coordinate.clone(),
            before: nostr::prelude::Timestamp::from_secs(4),
        }],
        ..Default::default()
    });
    // v3 is published and stopped unconfirmed: v1 is under the cutoff, so the pointer is cleared.
    store.write(CacheWrite {
        records: vec![v3.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(v3.event())))].into(),
        ..Default::default()
    });
    store.write(CacheWrite {
        removed: [v3.id()].into(),
        latest: [(coordinate, None)].into(),
        ..Default::default()
    });
    let profiles = Filter::new().kind(Kind::Metadata);
    assert!(store.query(&[profiles]).is_empty());
    assert_eq!(store.query(&[Filter::new().id(v1.id())]), vec![v1]);
}

#[test]
fn unflushed_stop_moves_the_pointer_back_and_unmarks_before_the_writer_runs() {
    let backend = SqliteStoreBackend::open(":memory:").unwrap();
    let (entered, _started) = mpsc::sync_channel(4);
    let (permit, release) = mpsc::sync_channel(4);
    let (applied, done) = mpsc::sync_channel(4);
    let store = EventStore::new(Gated {
        backend: backend.clone(),
        entered,
        release: Arc::new(Mutex::new(release)),
        applied,
    });
    let keys = Keys::generate();
    let build = |at: u64| {
        let event: Event = EventBuilder::new(Kind::Metadata, "x")
            .custom_created_at(nostr::prelude::Timestamp::from_secs(at))
            .finalize(&keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    };
    let (v1, v2) = (build(1), build(2));
    let coordinate = v1.event().coordinate().unwrap();
    let cutoff = DeletionTarget::Coordinate {
        coordinate: coordinate.clone(),
        before: nostr::prelude::Timestamp::from_secs(5),
    };
    let marker = DeletionTarget::Id {
        id: v1.id(),
        author: keys.public_key(),
    };
    store.write(CacheWrite {
        records: vec![v1.clone(), v2.clone()],
        latest: [(coordinate.clone(), Some(EventRank::of(v2.event())))].into(),
        deletions: vec![cutoff.clone(), marker.clone()],
        ..Default::default()
    });
    permit.send(()).unwrap();
    done.recv().unwrap();
    // The stop is unflushed: the writer is blocked on it.
    store.write(CacheWrite {
        removed: [v2.id()].into(),
        latest: [(coordinate.clone(), Some(EventRank::of(v1.event())))].into(),
        unmarks: vec![cutoff, marker],
        ..Default::default()
    });
    let state = store.latest(&coordinate).unwrap();
    assert_eq!(state.latest, Some(EventRank::of(v1.event())));
    assert_eq!(state.deleted_before, None);
    assert_eq!(store.is_deleted(&v1.id(), &keys.public_key()), Some(false));
    assert_eq!(store.versions(&coordinate).unwrap(), vec![v1.clone()]);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(
        backend.latest(&coordinate).unwrap().latest,
        Some(EventRank::of(v1.event()))
    );
    assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
    assert!(!backend.is_deleted(&v1.id(), &keys.public_key()).unwrap());
    // Clearing the pointer leaves nothing current.
    store.write(CacheWrite {
        latest: [(coordinate.clone(), None)].into(),
        ..Default::default()
    });
    assert_eq!(store.latest(&coordinate).unwrap().latest, None);
    permit.send(()).unwrap();
    done.recv().unwrap();
    assert_eq!(backend.latest(&coordinate).unwrap().latest, None);
}
