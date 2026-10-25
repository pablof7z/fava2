//! Read-visible additive storage and targeted event metadata.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays, deletion_targets,
    merge, pointer,
};
use fava_primitives::{Event, matches_filter};
use nostr::prelude::{Coordinate, EventId, Filter, PublicKey, Timestamp};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Physical storage of supplied changes; no Nostr interpretation belongs here beyond the shared
/// rules `pointer` and `deletion_targets`.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;
    /// Stores `change.event` and adds its relays, sets the coordinate pointer `pointer(change)`,
    /// marks `deletion_targets(event)` and hard-deletes `change.deletes`, in one transaction.
    fn write(&self, change: &EventChange) -> Result<(), Self::Error>;
    /// Hard-deletes `stopped`, removes the markers of `deletion_targets(stopped)`, and moves its
    /// coordinate's pointer to `restored` (or clears it) only if the pointer names `stopped`.
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) -> Result<(), Self::Error>;
    /// Every stored event matching any filter, ignoring `limit`: `EventStore` drops
    /// non-current versions before it applies limits, so a limited read here would come back short.
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventWithRelays>, Self::Error>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
}

/// Accepted changes are readable independently of physical writes.
pub trait EventCache: Send + Sync {
    /// Matching events, newest first (`created_at` descending, then ID ascending), each filter's
    /// limit applied. A filter naming an ID gets that exact stored version; any other filter gets
    /// only a coordinate's current version. Removed events are never returned.
    fn query(&self, filters: &[Filter]) -> Vec<EventWithRelays>;
    /// `None` is failure; a default state is a successful unknown coordinate.
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState>;
    /// Every stored version of a coordinate, replaced ones included, newest first. `None` is
    /// failure.
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventWithRelays>>;
    /// Exact author-qualified ID marker; coordinate cutoffs are read separately.
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool>;
    /// Stores `change.event` (skipped if ephemeral) and adds its relays. Makes it its
    /// coordinate's current version unless `superseded`. Marks `deletion_targets(event)`.
    /// Hard-deletes `deletes`.
    fn write(&self, change: &EventChange);
    /// `stopped` was never published. Hard-deletes its row and removes the markers of
    /// `deletion_targets(stopped)`. Only if the coordinate's pointer names `stopped.id`, the
    /// pointer moves to `restored` or is cleared when `restored` is `None`.
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>);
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

/// One queued write: a resolved change, or the undoing of an unpublished event.
enum Write {
    Change(EventChange),
    Stop {
        stopped: Event,
        restored: Option<EventWithRelays>,
    },
}

impl Write {
    /// The IDs whose stored row this write adds, merges into or removes.
    fn record_ids(&self) -> Vec<EventId> {
        match self {
            Self::Change(change) => change
                .event
                .iter()
                .map(EventWithRelays::id)
                .chain(change.deletes.iter().copied())
                .collect(),
            Self::Stop { stopped, .. } => vec![stopped.id],
        }
    }

    /// The coordinates and author-qualified IDs whose metadata this write changes.
    fn metadata(&self) -> (BTreeSet<Coordinate>, BTreeSet<(EventId, PublicKey)>) {
        let (event, pointer) = match self {
            Self::Change(change) => (
                change.event.as_ref().map(|e| &*e.event),
                pointer(change).map(|(coordinate, _)| coordinate),
            ),
            Self::Stop { stopped, .. } => (Some(stopped), stopped.coordinate()),
        };
        let mut coordinates: BTreeSet<_> = pointer.into_iter().collect();
        let mut ids = BTreeSet::new();
        for target in event.map(deletion_targets).unwrap_or_default() {
            match target {
                DeletionTarget::Id { id, author } => {
                    ids.insert((id, author));
                }
                DeletionTarget::Coordinate { coordinate, .. } => {
                    coordinates.insert(coordinate);
                }
            }
        }
        (coordinates, ids)
    }
}

/// An unflushed change to a coordinate's metadata, applied in write order over the stored state.
#[derive(Clone, Copy)]
enum CoordinateOp {
    Latest(EventRank),
    /// Only if the pointer names `if_current`, it moves to `to`; `None` clears it.
    Restore {
        if_current: EventId,
        to: Option<EventRank>,
    },
    Cutoff(Timestamp),
    Uncut(Timestamp),
}

#[derive(Default)]
struct Pending {
    next: u64,
    records: BTreeMap<EventId, (u64, Option<EventWithRelays>)>,
    coordinates: BTreeMap<Coordinate, Vec<(u64, CoordinateOp)>>,
    /// `true` is a marker, `false` a removed marker.
    deletions: BTreeMap<(EventId, PublicKey), (u64, bool)>,
}

impl Pending {
    fn insert(&mut self, write: &Write) -> u64 {
        self.next += 1;
        let seq = self.next;
        let mut coordinate_op = |coordinate: Coordinate, op| {
            self.coordinates
                .entry(coordinate)
                .or_default()
                .push((seq, op));
        };
        match write {
            Write::Change(change) => {
                if let Some((coordinate, rank)) = pointer(change) {
                    coordinate_op(coordinate, CoordinateOp::Latest(rank));
                }
                for target in change.event.iter().flat_map(|e| deletion_targets(&e.event)) {
                    match target {
                        DeletionTarget::Coordinate { coordinate, before } => {
                            coordinate_op(coordinate, CoordinateOp::Cutoff(before));
                        }
                        DeletionTarget::Id { id, author } => {
                            self.deletions.insert((id, author), (seq, true));
                        }
                    }
                }
                if let Some(incoming) = &change.event {
                    let mut incoming = incoming.clone();
                    if let Some((_, Some(previous))) = self.records.get(&incoming.id()) {
                        merge(&mut incoming, previous);
                    }
                    self.records.insert(incoming.id(), (seq, Some(incoming)));
                }
                for id in &change.deletes {
                    self.records.insert(*id, (seq, None));
                }
            }
            Write::Stop { stopped, restored } => {
                self.records.insert(stopped.id, (seq, None));
                if let Some(coordinate) = stopped.coordinate() {
                    coordinate_op(
                        coordinate,
                        CoordinateOp::Restore {
                            if_current: stopped.id,
                            to: restored.as_ref().map(|r| EventRank::of(&r.event)),
                        },
                    );
                }
                for target in deletion_targets(stopped) {
                    match target {
                        DeletionTarget::Coordinate { coordinate, before } => {
                            coordinate_op(coordinate, CoordinateOp::Uncut(before));
                        }
                        DeletionTarget::Id { id, author } => {
                            self.deletions.insert((id, author), (seq, false));
                        }
                    }
                }
            }
        }
        seq
    }

    fn complete(&mut self, seq: u64, write: &Write) {
        for id in write.record_ids() {
            if self
                .records
                .get(&id)
                .is_some_and(|(current, _)| *current == seq)
            {
                self.records.remove(&id);
            }
        }
        let (coordinates, ids) = write.metadata();
        for coordinate in coordinates {
            if let Some(ops) = self.coordinates.get_mut(&coordinate) {
                ops.retain(|(op_seq, _)| *op_seq != seq);
                if ops.is_empty() {
                    self.coordinates.remove(&coordinate);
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
    sender: mpsc::Sender<(u64, Arc<Write>)>,
    pending: Arc<Mutex<Pending>>,
    status: Arc<Status>,
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel::<(u64, Arc<Write>)>();
        let pending = Arc::new(Mutex::new(Pending::default()));
        let status = Arc::new(Status::default());
        std::thread::spawn({
            let backend = backend.clone();
            let pending = Arc::clone(&pending);
            let status = Arc::clone(&status);
            move || {
                for (seq, write) in receiver {
                    let written = match &*write {
                        Write::Change(change) => backend.write(change),
                        Write::Stop { stopped, restored } => {
                            backend.stop(stopped, restored.as_ref())
                        }
                    };
                    if written.is_err() {
                        status.write_failures.fetch_add(1, Ordering::Relaxed);
                    }
                    pending
                        .lock()
                        .expect("cache pending lock poisoned")
                        .complete(seq, &write);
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

    fn submit(&self, write: Write) {
        let write = Arc::new(write);
        let mut pending = self.pending.lock().expect("cache pending lock poisoned");
        let seq = pending.insert(&write);
        let _ = self.sender.send((seq, write));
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
    fn stored(&self, filters: &[Filter]) -> Option<BTreeMap<EventId, EventWithRelays>> {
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
                        .any(|filter| matches_filter(&record.event, filter)) =>
                {
                    records
                        .entry(id)
                        .and_modify(|held| merge(held, &record))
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
    fn query(&self, filters: &[Filter]) -> Vec<EventWithRelays> {
        let Some(records) = self.stored(filters) else {
            return Vec::new();
        };
        // Version selection: a filter naming an ID gets that exact version; any other filter
        // gets only the coordinate's current version, and never one at or before the
        // coordinate's deletion cutoff.
        let mut current = BTreeMap::<Coordinate, CoordinateState>::new();
        for record in records.values() {
            let Some(coordinate) = record.event.coordinate() else {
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
                .event
                .created_at
                .cmp(&left.event.created_at)
                .then_with(|| left.id().cmp(&right.id()))
        });
        let mut included = BTreeSet::new();
        for filter in filters {
            included.extend(
                records
                    .iter()
                    .filter(|record| {
                        matches_filter(&record.event, filter)
                            && (filter
                                .ids
                                .as_ref()
                                .is_some_and(|ids| ids.contains(&record.id()))
                                || record.event.coordinate().is_none_or(|coordinate| {
                                    let state = &current[&coordinate];
                                    state
                                        .latest
                                        .as_ref()
                                        .is_none_or(|rank| rank.id == record.id())
                                        && state
                                            .deleted_before
                                            .is_none_or(|at| record.event.created_at > at)
                                }))
                    })
                    .take(filter.limit.unwrap_or(usize::MAX))
                    .map(EventWithRelays::id),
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
                CoordinateOp::Latest(rank) => state.latest = Some(rank),
                CoordinateOp::Restore { if_current, to } => {
                    if state.latest.is_some_and(|rank| rank.id == if_current) {
                        state.latest = to;
                    }
                }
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

    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventWithRelays>> {
        let mut versions: Vec<_> = self
            .stored(&[Filter::new()
                .kind(coordinate.kind)
                .author(coordinate.public_key)])?
            .into_values()
            .filter(|record| record.event.coordinate().as_ref() == Some(coordinate))
            .collect();
        versions.sort_by(|left, right| {
            right
                .event
                .created_at
                .cmp(&left.event.created_at)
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

    fn write(&self, change: &EventChange) {
        let mut change = change.clone();
        if change
            .event
            .as_ref()
            .is_some_and(|e| e.event.kind.is_ephemeral())
        {
            change.event = None;
        }
        if change.event.is_none() && change.deletes.is_empty() {
            return;
        }
        self.submit(Write::Change(change));
    }

    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>) {
        self.submit(Write::Stop {
            stopped: stopped.clone(),
            restored: restored.cloned(),
        });
    }
}
