//! Read-visible additive storage and targeted event metadata.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays, expired, merge,
    pointer,
};
use fava_primitives::{
    Coordinate, Event, EventId, FilterSnapshot, PublicKey, RelayUrl, Timestamp, is_ephemeral,
    matches_filter,
};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::sync::{Arc, Mutex, mpsc};

/// Physical storage of supplied event and metadata changes.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;
    /// Stores `change.event` and adds its relays, sets the coordinate pointer `pointer(change)`,
    /// records `change.mark_deleted` and hard-deletes `change.deletes`, in one transaction.
    fn write(&self, change: &EventChange) -> Result<(), Self::Error>;
    /// Hard-deletes `stopped`, removes the supplied markers, and moves its
    /// coordinate's pointer to `restored` (or clears it) only if the pointer names `stopped`.
    fn stop(
        &self,
        stopped: &Event,
        restored: Option<&EventWithRelays>,
        unmark: &[DeletionTarget],
    ) -> Result<(), Self::Error>;
    /// The newest stored events matching each filter: at most `limit` per filter when a filter
    /// has one, every match otherwise, in `created_at` descending then ID ascending order so an
    /// index on `created_at` can serve the limit. The union over all filters, in no promised
    /// order. `EventStore` drops non-current, expired and wrong-relay events afterward and does
    /// not read again to fill the vacated places, so a caller can get fewer than `limit`.
    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error>;
    /// How many events are stored: every version of a replaceable event the backend still holds,
    /// expired events nothing has found yet included. Deletion markers and coordinate records are
    /// not events and are not counted.
    fn count(&self) -> Result<u64, Self::Error>;
}

/// The limit a filter without one and without `ids` gets in `EventCache::query`; a filter naming
/// IDs gets its ID count.
pub const DEFAULT_QUERY_LIMIT: usize = 500;

/// Accepted changes are readable independently of physical writes.
pub trait EventCache: Send + Sync {
    /// Matching events, newest first (`created_at` descending, then ID ascending). Each filter's
    /// limit applies, the filter's ID count when it names IDs and `DEFAULT_QUERY_LIMIT` otherwise; an explicit limit wins even when
    /// larger. A filter naming an ID gets that exact stored version; any other filter gets only
    /// a coordinate's current version. Removed and expired events are never returned, and an
    /// expired one found is deleted. `admitted_relays` of `Some` restricts results to events seen
    /// on at least one of them or currently intended for one; `None` admits every event.
    ///
    /// The answer is not a completeness guarantee: the limited read happens before version
    /// selection, expiry and relay admission drop events, so fewer than the limit can come back
    /// while more matching events exist.
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventWithRelays>;
    /// `None` is failure; a default state is a successful unknown coordinate.
    fn latest(&self, coordinate: &Coordinate) -> Option<CoordinateState>;
    /// Every stored version of a coordinate, replaced ones included, newest first. `None` is
    /// failure.
    fn versions(&self, coordinate: &Coordinate) -> Option<Vec<EventWithRelays>>;
    /// Exact author-qualified ID marker; coordinate cutoffs are read separately.
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Option<bool>;
    /// How many events are stored, as [`StoreBackend::count`]. `None` is failure. A peek, not a
    /// query: writes not yet applied are not counted, so just after a write it can disagree with
    /// `query`.
    fn count(&self) -> Option<u64>;
    /// Replaces the relays this event is currently intended for. This read projection stays in
    /// memory; the publication owner supplies it again after reopening.
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>);
    /// The current intended-relay projection, distinct from confirmed event provenance.
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl>;
    /// Stores `change.event` (skipped if ephemeral) and adds its relays. Makes it its
    /// coordinate's current version unless `superseded`. Records `mark_deleted`.
    /// Hard-deletes `deletes`.
    fn write(&self, change: &EventChange);
    /// `stopped` was never published. Hard-deletes its row and removes the supplied markers.
    /// Only if the coordinate's pointer names `stopped.id`, the
    /// pointer moves to `restored` or is cleared when `restored` is `None`.
    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>, unmark: &[DeletionTarget]);
}

/// One queued write: a resolved change, or the undoing of an unpublished event.
enum Write {
    Change(EventChange),
    Stop {
        stopped: Event,
        restored: Option<EventWithRelays>,
        unmark: Vec<DeletionTarget>,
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
        let (targets, pointer) = match self {
            Self::Change(change) => (
                &change.mark_deleted,
                pointer(change).map(|(coordinate, _)| coordinate),
            ),
            Self::Stop {
                stopped, unmark, ..
            } => (unmark, stopped.coordinate()),
        };
        let mut coordinates: BTreeSet<_> = pointer.into_iter().collect();
        let mut ids = BTreeSet::new();
        for target in targets {
            match target {
                DeletionTarget::Id { id, author } => {
                    ids.insert((*id, *author));
                }
                DeletionTarget::Coordinate { coordinate, .. } => {
                    coordinates.insert(coordinate.clone());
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
                for target in &change.mark_deleted {
                    match target {
                        DeletionTarget::Coordinate { coordinate, before } => {
                            coordinate_op(coordinate.clone(), CoordinateOp::Cutoff(*before));
                        }
                        DeletionTarget::Id { id, author } => {
                            self.deletions.insert((*id, *author), (seq, true));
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
            Write::Stop {
                stopped,
                restored,
                unmark,
            } => {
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
                for target in unmark {
                    match target {
                        DeletionTarget::Coordinate { coordinate, before } => {
                            coordinate_op(coordinate.clone(), CoordinateOp::Uncut(*before));
                        }
                        DeletionTarget::Id { id, author } => {
                            self.deletions.insert((*id, *author), (seq, false));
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
    intended_relays: Arc<Mutex<BTreeMap<EventId, BTreeSet<RelayUrl>>>>,
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel::<(u64, Arc<Write>)>();
        let pending = Arc::new(Mutex::new(Pending::default()));
        std::thread::spawn({
            let backend = backend.clone();
            let pending = Arc::clone(&pending);
            move || {
                for (seq, write) in receiver {
                    let _ = match &*write {
                        Write::Change(change) => backend.write(change),
                        Write::Stop {
                            stopped,
                            restored,
                            unmark,
                        } => backend.stop(stopped, restored.as_ref(), unmark),
                    };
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
            intended_relays: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    fn submit(&self, write: Write) {
        let write = Arc::new(write);
        let mut pending = self.pending.lock().expect("cache pending lock poisoned");
        let seq = pending.insert(&write);
        let _ = self.sender.send((seq, write));
    }
}

/// Whether every filter names IDs (and there is at least one filter).
fn names_ids(filters: &[FilterSnapshot]) -> bool {
    !filters.is_empty() && filters.iter().all(|filter| filter.ids.is_some())
}

impl<B: Clone> Clone for EventStore<B> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            sender: self.sender.clone(),
            pending: self.pending.clone(),
            intended_relays: self.intended_relays.clone(),
        }
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    /// The backend's limited read of every filter, unflushed writes included. A filter without
    /// a limit reads every match.
    fn stored(&self, filters: &[FilterSnapshot]) -> Option<BTreeMap<EventId, EventWithRelays>> {
        // Snapshot before the backend read: a write absent from pending is committed, so the
        // read sees it.
        let pending: Vec<_> = {
            let pending = self.pending.lock().expect("cache pending lock poisoned");
            if names_ids(filters) {
                filters
                    .iter()
                    .filter_map(|filter| filter.ids.as_ref())
                    .flatten()
                    .filter_map(|id| {
                        pending
                            .records
                            .get(id)
                            .map(|(_, record)| (*id, record.clone()))
                    })
                    .collect()
            } else {
                pending
                    .records
                    .iter()
                    .map(|(id, (_, record))| (*id, record.clone()))
                    .collect()
            }
        };
        let stored = self.backend.read(filters).ok()?;
        let mut records: BTreeMap<_, _> = stored.into_iter().map(|r| (r.id(), r)).collect();
        for (id, record) in pending {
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
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Vec<EventWithRelays> {
        let filters: Vec<FilterSnapshot> = filters
            .iter()
            .cloned()
            .map(|mut filter| {
                let default = filter
                    .ids
                    .as_ref()
                    .map_or(DEFAULT_QUERY_LIMIT, BTreeSet::len);
                filter.limit.get_or_insert(default);
                filter
            })
            .collect();
        let Some(mut records) = self.stored(&filters) else {
            return Vec::new();
        };
        // An expired event is never returned, and is deleted so it cannot linger.
        let now = Timestamp::now();
        let lapsed: Vec<EventId> = records
            .values()
            .filter(|record| expired(&record.event, now))
            .map(EventWithRelays::id)
            .collect();
        if !lapsed.is_empty() {
            for id in &lapsed {
                records.remove(id);
            }
            self.write(&EventChange {
                deletes: lapsed,
                ..Default::default()
            });
        }
        // Version selection: a filter naming an ID gets that exact version; any other filter
        // gets only the coordinate's current version, and never one at or before the
        // coordinate's deletion cutoff.
        // When every filter names IDs, each match is its exact version and no coordinate state
        // is read.
        let mut current = BTreeMap::<Coordinate, CoordinateState>::new();
        if !names_ids(&filters) {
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
        let intended = self
            .intended_relays
            .lock()
            .expect("cache intentions lock poisoned");
        for filter in &filters {
            included.extend(
                records
                    .iter()
                    .filter(|record| {
                        matches_filter(&record.event, filter)
                            && admitted_relays.is_none_or(|relays| {
                                !record.relays.is_disjoint(relays)
                                    || intended
                                        .get(&record.id())
                                        .is_some_and(|pending| !pending.is_disjoint(relays))
                            })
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
        let mut state = self.backend.latest(coordinate).ok()?;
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
            .stored(&[FilterSnapshot::new()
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
        self.backend.is_deleted(id, author).ok()
    }

    fn count(&self) -> Option<u64> {
        self.backend.count().ok()
    }

    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>) {
        let mut intended = self
            .intended_relays
            .lock()
            .expect("cache intentions lock poisoned");
        if relays.is_empty() {
            intended.remove(&id);
        } else {
            intended.insert(id, relays);
        }
    }

    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl> {
        self.intended_relays
            .lock()
            .expect("cache intentions lock poisoned")
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    fn write(&self, change: &EventChange) {
        let mut change = change.clone();
        if change
            .event
            .as_ref()
            .is_some_and(|e| is_ephemeral(e.event.kind))
        {
            change.event = None;
        }
        if change.event.is_none() && change.deletes.is_empty() && change.mark_deleted.is_empty() {
            return;
        }
        self.submit(Write::Change(change));
    }

    fn stop(&self, stopped: &Event, restored: Option<&EventWithRelays>, unmark: &[DeletionTarget]) {
        self.submit(Write::Stop {
            stopped: stopped.clone(),
            restored: restored.cloned(),
            unmark: unmark.to_vec(),
        });
    }
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
pub use uniffi::AnyEventCache;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();
