//! Read-visible additive storage and targeted event metadata.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventRank, EventRecord, matches_filter, merge_record,
};
use nostr::prelude::{Coordinate, EventId, Filter, PublicKey, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Physical storage of supplied updates; no Nostr interpretation belongs here.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;
    fn write(&self, update: &CacheWrite) -> Result<(), Self::Error>;
    /// Every stored record matching any filter, ignoring `limit`: `EventStore` drops
    /// non-current versions before it applies limits, so a limited read here would come back short.
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
}

/// Accepted updates are readable independently of physical writes.
pub trait EventCache: Send + Sync {
    /// Matching events, newest first (`created_at` descending, then ID ascending), each filter's
    /// limit applied. A filter naming an ID gets that exact stored version; any other filter gets
    /// only a coordinate's current version. Removed events are never returned.
    fn query(&self, filters: &[Filter]) -> Vec<EventRecord>;
    /// `None` is failure; a default state is a successful unknown coordinate.
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState>;
    /// Every stored version of a coordinate, replaced ones included, newest first. `None` is
    /// failure.
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventRecord>>;
    /// Exact author-qualified ID marker; coordinate cutoffs are read separately.
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool>;
    fn write(&self, update: CacheWrite);
}

/// Additive events and fava-events' already-interpreted decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheWrite {
    pub records: Vec<EventRecord>,
    /// Each coordinate's current-version pointer; `None` clears it.
    pub latest: BTreeMap<Coordinate, Option<EventRank>>,
    pub deletions: Vec<DeletionTarget>,
    pub removed: BTreeSet<EventId>,
    /// Markers of a stopped deletion. An ID marker is removed. A coordinate cutoff is cleared
    /// only when it equals the target's `before`.
    pub unmarks: Vec<DeletionTarget>,
}

impl CacheWrite {
    /// The coordinates and author-qualified IDs whose metadata this write changes.
    fn metadata(&self) -> (BTreeSet<&Coordinate>, BTreeSet<(EventId, PublicKey)>) {
        let mut coordinates: BTreeSet<_> = self.latest.keys().collect();
        let mut ids = BTreeSet::new();
        for target in self.deletions.iter().chain(&self.unmarks) {
            match target {
                DeletionTarget::Id { id, author } => {
                    ids.insert((*id, *author));
                }
                DeletionTarget::Coordinate { coordinate, .. } => {
                    coordinates.insert(coordinate);
                }
            }
        }
        (coordinates, ids)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventStoreStatus {
    pub read_failures: u64,
    pub write_failures: u64,
}

#[derive(Default)]
struct Status {
    read_failures: AtomicU64,
    write_failures: AtomicU64,
}

/// An unflushed change to a coordinate's metadata, applied in write order over the stored state.
#[derive(Clone, Copy)]
enum CoordinateOp {
    Latest(Option<EventRank>),
    Cutoff(Timestamp),
    Uncut(Timestamp),
}

#[derive(Default)]
struct Pending {
    next: u64,
    records: BTreeMap<EventId, (u64, Option<EventRecord>)>,
    coordinates: BTreeMap<Coordinate, Vec<(u64, CoordinateOp)>>,
    /// `true` is a marker, `false` a removed marker.
    deletions: BTreeMap<(EventId, PublicKey), (u64, bool)>,
}

impl Pending {
    fn insert(&mut self, update: &CacheWrite) -> u64 {
        self.next += 1;
        let seq = self.next;
        for record in &update.records {
            let mut incoming = record.clone();
            if let Some((_, Some(previous))) = self.records.get(&record.id()) {
                merge_record(&mut incoming, previous);
            }
            self.records.insert(record.id(), (seq, Some(incoming)));
        }
        for id in &update.removed {
            self.records.insert(*id, (seq, None));
        }
        let mut coordinate_op = |coordinate: &Coordinate, op| {
            self.coordinates
                .entry(coordinate.clone())
                .or_default()
                .push((seq, op));
        };
        for (coordinate, rank) in &update.latest {
            coordinate_op(coordinate, CoordinateOp::Latest(*rank));
        }
        for deletion in &update.deletions {
            if let DeletionTarget::Coordinate { coordinate, before } = deletion {
                coordinate_op(coordinate, CoordinateOp::Cutoff(*before));
            }
        }
        for unmark in &update.unmarks {
            if let DeletionTarget::Coordinate { coordinate, before } = unmark {
                coordinate_op(coordinate, CoordinateOp::Uncut(*before));
            }
        }
        for deletion in &update.deletions {
            if let DeletionTarget::Id { id, author } = deletion {
                self.deletions.insert((*id, *author), (seq, true));
            }
        }
        for unmark in &update.unmarks {
            if let DeletionTarget::Id { id, author } = unmark {
                self.deletions.insert((*id, *author), (seq, false));
            }
        }
        seq
    }

    fn complete(&mut self, seq: u64, update: &CacheWrite) {
        for id in update
            .records
            .iter()
            .map(EventRecord::id)
            .chain(update.removed.iter().copied())
        {
            if self
                .records
                .get(&id)
                .is_some_and(|(current, _)| *current == seq)
            {
                self.records.remove(&id);
            }
        }
        let (coordinates, ids) = update.metadata();
        for coordinate in coordinates {
            if let Some(ops) = self.coordinates.get_mut(coordinate) {
                ops.retain(|(op_seq, _)| *op_seq != seq);
                if ops.is_empty() {
                    self.coordinates.remove(coordinate);
                }
            }
        }
        for id in ids {
            if self
                .deletions
                .get(&id)
                .is_some_and(|(marker_seq, _)| *marker_seq == seq)
            {
                self.deletions.remove(&id);
            }
        }
    }
}

/// One physical writer and indexed unflushed state, shared by clones.
pub struct EventStore<B> {
    backend: B,
    sender: mpsc::Sender<(u64, Arc<CacheWrite>)>,
    pending: Arc<Mutex<Pending>>,
    status: Arc<Status>,
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel::<(u64, Arc<CacheWrite>)>();
        let pending = Arc::new(Mutex::new(Pending::default()));
        let status = Arc::new(Status::default());
        std::thread::spawn({
            let backend = backend.clone();
            let pending = Arc::clone(&pending);
            let status = Arc::clone(&status);
            move || {
                for (seq, update) in receiver {
                    if backend.write(&update).is_err() {
                        status.write_failures.fetch_add(1, Ordering::Relaxed);
                    }
                    pending
                        .lock()
                        .expect("cache pending lock poisoned")
                        .complete(seq, &update);
                }
            }
        });
        Self {
            backend,
            sender,
            pending,
            status,
        }
    }

    pub fn status(&self) -> EventStoreStatus {
        EventStoreStatus {
            read_failures: self.status.read_failures.load(Ordering::Relaxed),
            write_failures: self.status.write_failures.load(Ordering::Relaxed),
        }
    }

    fn read<T>(&self, result: Result<T, B::Error>) -> Option<T> {
        result
            .map_err(|_| {
                self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            })
            .ok()
    }
}

impl<B: Clone> Clone for EventStore<B> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            sender: self.sender.clone(),
            pending: self.pending.clone(),
            status: self.status.clone(),
        }
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    /// Every stored version matching any filter, unflushed writes included, limits ignored.
    fn stored(&self, filters: &[Filter]) -> Option<BTreeMap<EventId, EventRecord>> {
        let pending = self
            .pending
            .lock()
            .expect("cache pending lock poisoned")
            .records
            .clone();
        let stored = self.read(self.backend.read(filters))?;
        let mut records: BTreeMap<_, _> = stored.into_iter().map(|r| (r.id(), r)).collect();
        for (id, (_, record)) in pending {
            match record {
                Some(record)
                    if filters
                        .iter()
                        .any(|filter| matches_filter(record.event(), filter)) =>
                {
                    records
                        .entry(id)
                        .and_modify(|held| merge_record(held, &record))
                        .or_insert(record);
                }
                None => {
                    records.remove(&id);
                }
                _ => {}
            }
        }
        Some(records)
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventCache for EventStore<B> {
    fn query(&self, filters: &[Filter]) -> Vec<EventRecord> {
        let Some(records) = self.stored(filters) else {
            return Vec::new();
        };
        // Version selection: a filter naming an ID gets that exact version; any other filter
        // gets only the coordinate's current version, and never one at or before the
        // coordinate's deletion cutoff.
        let mut current = BTreeMap::<Coordinate, CoordinateState>::new();
        for record in records.values() {
            let Some(coordinate) = record.event().coordinate() else {
                continue;
            };
            if current.contains_key(&coordinate) {
                continue;
            }
            let Some(state) = self.latest(&coordinate) else {
                return Vec::new();
            };
            current.insert(coordinate, state);
        }
        let mut records: Vec<_> = records.into_values().collect();
        records.sort_by(|left, right| {
            right
                .event()
                .created_at
                .cmp(&left.event().created_at)
                .then_with(|| left.id().cmp(&right.id()))
        });
        let mut included = BTreeSet::new();
        for filter in filters {
            included.extend(
                records
                    .iter()
                    .filter(|record| {
                        matches_filter(record.event(), filter)
                            && (filter
                                .ids
                                .as_ref()
                                .is_some_and(|ids| ids.contains(&record.id()))
                                || record.event().coordinate().is_none_or(|coordinate| {
                                    let state = &current[&coordinate];
                                    state
                                        .latest
                                        .as_ref()
                                        .is_none_or(|rank| rank.id == record.id())
                                        && state
                                            .deleted_before
                                            .is_none_or(|at| record.event().created_at > at)
                                }))
                    })
                    .take(filter.limit.unwrap_or(usize::MAX))
                    .map(EventRecord::id),
            );
        }
        records.retain(|record| included.contains(&record.id()));
        records
    }

    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState> {
        let pending = self
            .pending
            .lock()
            .expect("cache pending lock poisoned")
            .coordinates
            .get(coordinate)
            .cloned();
        let mut state = self.read(self.backend.latest(coordinate))?;
        for (_, op) in pending.into_iter().flatten() {
            match op {
                CoordinateOp::Latest(rank) => state.latest = rank,
                CoordinateOp::Cutoff(at) => {
                    state.deleted_before = Some(state.deleted_before.map_or(at, |old| old.max(at)));
                }
                CoordinateOp::Uncut(at) => {
                    if state.deleted_before == Some(at) {
                        state.deleted_before = None;
                    }
                }
            }
        }
        Some(state)
    }

    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventRecord>> {
        let mut versions: Vec<_> = self
            .stored(&[Filter::new()
                .kind(coordinate.kind)
                .author(coordinate.public_key)])?
            .into_values()
            .filter(|record| record.event().coordinate().as_ref() == Some(coordinate))
            .collect();
        versions.sort_by(|left, right| {
            right
                .event()
                .created_at
                .cmp(&left.event().created_at)
                .then_with(|| left.id().cmp(&right.id()))
        });
        Some(versions)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool> {
        if let Some((_, marked)) = self
            .pending
            .lock()
            .expect("cache pending lock poisoned")
            .deletions
            .get(&(*id, *author))
        {
            return Some(*marked);
        }
        self.read(self.backend.is_deleted(id, author))
    }

    fn write(&self, mut update: CacheWrite) {
        update.records.retain(|r| !r.event().kind.is_ephemeral());
        if update == CacheWrite::default() {
            return;
        }
        let update = Arc::new(update);
        let mut pending = self.pending.lock().expect("cache pending lock poisoned");
        let seq = pending.insert(&update);
        let _ = self.sender.send((seq, update));
    }
}
