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
use std::sync::{Arc, Mutex, RwLock, mpsc};

/// Error returned when a backing [`StoreBackend`] read fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheError(pub String);

impl std::fmt::Display for CacheError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for CacheError {}

/// Physical storage of supplied event and metadata changes.
pub trait StoreBackend: Send + Sync + 'static {
    type Error: Error + Send + Sync + 'static;
    /// Applies all changes in order as one transaction, or applies none if it fails.
    /// Each change adds its event and relays, sets its coordinate pointer, records its deletion
    /// markers, and hard-deletes `deletes` and `replaces`. An empty slice does nothing.
    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error>;
    /// Hard-deletes `stopped`, removes the supplied markers, and clears its
    /// coordinate's pointer only if the pointer names `stopped`.
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error>;
    /// The newest non-expired stored events matching each filter: at most `limit` per filter when
    /// a filter has one, every match otherwise, in `created_at` descending then ID ascending order
    /// so an index on `created_at` can serve the limit. The union over all filters, in no promised
    /// order. `EventStore` drops events outside `admitted_relays` or at/before a coordinate's
    /// deletion cutoff afterward and does not read again to fill the vacated places.
    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error>;
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error>;
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error>;
    /// How many events are stored: every event the backend still holds, expired events nothing has
    /// found yet included. Deletion markers and coordinate records are not events and are not
    /// counted.
    fn count(&self) -> Result<u64, Self::Error>;
}

/// The limit a filter without one and without `ids` gets in `EventCache::query`; a filter naming
/// IDs gets its ID count.
pub const DEFAULT_QUERY_LIMIT: usize = 500;

/// Accepted changes are readable independently of physical writes.
pub trait EventCache: Send + Sync + 'static {
    /// Matching events, newest first (`created_at` descending, then ID ascending). Each filter's
    /// limit applies, the filter's ID count when it names IDs and `DEFAULT_QUERY_LIMIT` otherwise;
    /// an explicit limit wins even when larger. Removed and expired events are never returned, and
    /// any unflushed expired event found is deleted. Non-ID filters exclude events at or before
    /// their coordinate's deletion cutoff. `admitted_relays` of `Some` restricts results to events
    /// seen on at least one of them or currently intended for one; `None` admits every event.
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError>;
    /// A default state is a successful unknown coordinate.
    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError>;
    /// Exact author-qualified ID marker; coordinate cutoffs are read separately.
    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError>;
    /// How many events are stored, as [`StoreBackend::count`]. A peek, not a query: writes not yet
    /// applied are not counted, so just after a write it can disagree with `query`.
    fn count(&self) -> Result<u64, CacheError>;
    /// Replaces the relays this event is currently intended for. This read projection stays in
    /// memory; the publication owner supplies it again after reopening.
    fn set_intended_relays(&self, id: EventId, relays: BTreeSet<RelayUrl>);
    /// The current intended-relay projection, distinct from confirmed event provenance.
    fn intended_relays(&self, id: &EventId) -> BTreeSet<RelayUrl>;
    /// Makes the ordered changes visible together to each query and queues them for physical
    /// storage. A failed physical write can drop the whole submission. Ephemeral events are not
    /// stored, and an empty slice does nothing.
    fn write(&self, changes: &[EventChange]);
    /// `stopped` was never published. Hard-deletes its row, removes the supplied markers, and
    /// clears its coordinate's pointer only if the pointer names `stopped.id`.
    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]);
    /// Blocks until all previously enqueued background writes have completed.
    fn flush(&self);
}

/// Resolves NIP-09 `Id` (author-verified) and `Coordinate` (current version `<= before`) targets
/// against `EventCache`. Shared by `fava-events` and `fava-relay-server`.
pub fn resolve_deletions(
    cache: &dyn EventCache,
    targets: &[DeletionTarget],
) -> Result<Vec<EventId>, CacheError> {
    let mut id_targets = Vec::new();
    let mut unique_ids = BTreeSet::new();
    let mut deletes = BTreeSet::new();
    for target in targets {
        match target {
            DeletionTarget::Id { id, author } => {
                id_targets.push((*id, *author));
                unique_ids.insert(*id);
            }
            DeletionTarget::Coordinate { coordinate, before } => {
                if let Some(current) = cache
                    .latest(coordinate)?
                    .latest
                    .filter(|current| current.created_at <= *before)
                {
                    deletes.insert(current.id);
                }
            }
        }
    }
    if !unique_ids.is_empty() {
        let records = cache.query(&[FilterSnapshot::new().ids(unique_ids)], None)?;
        let authors: BTreeMap<EventId, PublicKey> = records
            .into_iter()
            .map(|record| (record.id(), record.event.pubkey))
            .collect();
        for (id, author) in id_targets {
            if authors.get(&id) == Some(&author) {
                deletes.insert(id);
            }
        }
    }
    Ok(deletes.into_iter().collect())
}

/// One queued write: a resolved change, the undoing of an unpublished event, or a flush barrier.
enum Write {
    Change(EventChange),
    Batch(Vec<EventChange>),
    Stop {
        stopped: Event,
        unmark: Vec<DeletionTarget>,
    },
    Flush(mpsc::SyncSender<()>),
}

impl Write {
    fn changes_multiple_facts(&self) -> bool {
        match self {
            Self::Batch(_) => true,
            Self::Change(change) => {
                !change.deletes.is_empty()
                    || !change.replaces.is_empty()
                    || !change.mark_deleted.is_empty()
            }
            Self::Stop { stopped, unmark } => stopped.coordinate().is_some() || !unmark.is_empty(),
            Self::Flush(_) => false,
        }
    }

    fn changes(&self) -> &[EventChange] {
        match self {
            Self::Change(change) => std::slice::from_ref(change),
            Self::Batch(changes) => changes,
            Self::Stop { .. } | Self::Flush(_) => &[],
        }
    }

    /// The IDs whose stored row this write adds, merges into or removes.
    fn record_ids(&self) -> Vec<EventId> {
        match self {
            Self::Change(_) | Self::Batch(_) => self
                .changes()
                .iter()
                .flat_map(|change| {
                    change
                        .event
                        .iter()
                        .map(EventWithRelays::id)
                        .chain(change.deletes.iter().copied())
                        .chain(change.replaces.iter().copied())
                })
                .collect(),
            Self::Stop { stopped, .. } => vec![stopped.id],
            Self::Flush(_) => Vec::new(),
        }
    }

    /// The coordinates and author-qualified IDs whose metadata this write changes.
    fn metadata(&self) -> (BTreeSet<Coordinate>, BTreeSet<(EventId, PublicKey)>) {
        let changes = self.changes();
        let mut coordinates: BTreeSet<_> = changes
            .iter()
            .filter_map(|change| pointer(change).map(|(coordinate, _)| coordinate))
            .collect();
        let mut ids = BTreeSet::new();
        let unmark = match self {
            Self::Stop { stopped, unmark } => {
                coordinates.extend(stopped.coordinate());
                unmark.as_slice()
            }
            _ => &[],
        };
        let targets = changes
            .iter()
            .flat_map(|change| &change.mark_deleted)
            .chain(unmark);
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
    /// Clears the pointer only if it names this event.
    ClearIfCurrent(EventId),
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
            Write::Change(_) | Write::Batch(_) => {
                for change in write.changes() {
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
                    for id in change.deletes.iter().chain(&change.replaces) {
                        self.records.insert(*id, (seq, None));
                    }
                }
            }
            Write::Stop { stopped, unmark } => {
                self.records.insert(stopped.id, (seq, None));
                if let Some(coordinate) = stopped.coordinate() {
                    coordinate_op(coordinate, CoordinateOp::ClearIfCurrent(stopped.id));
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
            Write::Flush(_) => {}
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

#[derive(Default)]
struct Overlay {
    pending: Mutex<Pending>,
    /// Multi-effect submissions and their retirement wait for a query's entire read. The writer
    /// does the physical transaction outside this lock, while all submitted effects are pending.
    visibility: RwLock<()>,
}

/// One physical writer and indexed unflushed state, shared by clones.
pub struct EventStore<B> {
    backend: B,
    sender: mpsc::Sender<(u64, Arc<Write>)>,
    overlay: Arc<Overlay>,
    intended_relays: Arc<Mutex<BTreeMap<EventId, BTreeSet<RelayUrl>>>>,
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel::<(u64, Arc<Write>)>();
        let overlay = Arc::new(Overlay::default());
        std::thread::spawn({
            let backend = backend.clone();
            let overlay = Arc::clone(&overlay);
            move || {
                for (seq, write) in receiver {
                    match &*write {
                        Write::Change(_) | Write::Batch(_) => {
                            let _ = backend.write(write.changes());
                            let _visibility = write.changes_multiple_facts().then(|| {
                                overlay
                                    .visibility
                                    .write()
                                    .expect("cache visibility lock poisoned")
                            });
                            let mut pending =
                                overlay.pending.lock().expect("cache pending lock poisoned");
                            pending.complete(seq, &write);
                        }
                        Write::Stop { stopped, unmark } => {
                            let _ = backend.stop(stopped, unmark);
                            let _visibility = write.changes_multiple_facts().then(|| {
                                overlay
                                    .visibility
                                    .write()
                                    .expect("cache visibility lock poisoned")
                            });
                            overlay
                                .pending
                                .lock()
                                .expect("cache pending lock poisoned")
                                .complete(seq, &write);
                        }
                        Write::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            }
        });
        Self {
            backend,
            sender,
            overlay,
            intended_relays: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// Blocks until all previously enqueued background writes have completed.
    pub fn flush(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        {
            let _pending = self
                .overlay
                .pending
                .lock()
                .expect("cache pending lock poisoned");
            if self.sender.send((0, Arc::new(Write::Flush(done)))).is_err() {
                return;
            }
        }
        let _ = wait.recv();
    }

    fn submit(&self, write: Write) {
        let write = Arc::new(write);
        let _visibility = write.changes_multiple_facts().then(|| {
            self.overlay
                .visibility
                .write()
                .expect("cache visibility lock poisoned")
        });
        let mut pending = self
            .overlay
            .pending
            .lock()
            .expect("cache pending lock poisoned");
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
            overlay: self.overlay.clone(),
            intended_relays: self.intended_relays.clone(),
        }
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    /// The backend's limited read of every filter, unflushed writes included. A filter without
    /// a limit reads every match.
    fn stored(
        &self,
        filters: &[FilterSnapshot],
    ) -> Result<BTreeMap<EventId, EventWithRelays>, CacheError> {
        // Snapshot before the backend read: a write absent from pending is committed, so the
        // read sees it.
        let pending: Vec<_> = {
            let pending = self
                .overlay
                .pending
                .lock()
                .expect("cache pending lock poisoned");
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
        let stored = self
            .backend
            .read(filters)
            .map_err(|error| CacheError(error.to_string()))?;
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
        Ok(records)
    }

    fn read_visible(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<(Vec<EventWithRelays>, Vec<EventId>), CacheError> {
        let mut records = self.stored(filters)?;
        // The caller schedules cleanup after releasing the read lock.
        let now = Timestamp::now();
        let lapsed: Vec<EventId> = records
            .values()
            .filter(|record| expired(&record.event, now))
            .map(EventWithRelays::id)
            .collect();
        for id in &lapsed {
            records.remove(id);
        }
        // Coordinate deletion cutoff enforcement: non-ID filters never return a coordinate's
        // event at or before its deletion cutoff. When every filter names IDs, no coordinate
        // state is read.
        let mut current = BTreeMap::<Coordinate, CoordinateState>::new();
        if !names_ids(filters) {
            for record in records.values() {
                let Some(coordinate) = record.event.coordinate() else {
                    continue;
                };
                if current.contains_key(&coordinate) {
                    continue;
                }
                let state = self.latest(&coordinate)?;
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
        for filter in filters {
            included.extend(
                records
                    .iter()
                    .filter(|record| {
                        matches_filter(&record.event, filter)
                            && record.admitted_by(admitted_relays, || intended.get(&record.id()))
                            && (filter
                                .ids
                                .as_ref()
                                .is_some_and(|ids| ids.contains(&record.id()))
                                || record.event.coordinate().is_none_or(|coordinate| {
                                    current[&coordinate]
                                        .deleted_before
                                        .is_none_or(|at| record.event.created_at > at)
                                }))
                    })
                    .take(filter.limit.unwrap_or(usize::MAX))
                    .map(EventWithRelays::id),
            );
        }
        records.retain(|record| included.contains(&record.id()));
        Ok((records, lapsed))
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventCache for EventStore<B> {
    fn query(
        &self,
        filters: &[FilterSnapshot],
        admitted_relays: Option<&BTreeSet<RelayUrl>>,
    ) -> Result<Vec<EventWithRelays>, CacheError> {
        let filters: Vec<_> = filters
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
        let (records, lapsed) = {
            let _visibility = self
                .overlay
                .visibility
                .read()
                .expect("cache visibility lock poisoned");
            self.read_visible(&filters, admitted_relays)?
        };
        if !lapsed.is_empty() {
            self.write(&[EventChange {
                deletes: lapsed,
                ..Default::default()
            }]);
        }
        Ok(records)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, CacheError> {
        let pending = self
            .overlay
            .pending
            .lock()
            .expect("cache pending lock poisoned")
            .coordinates
            .get(coordinate)
            .cloned();
        let mut state = self
            .backend
            .latest(coordinate)
            .map_err(|error| CacheError(error.to_string()))?;
        for (_, op) in pending.into_iter().flatten() {
            match op {
                CoordinateOp::Latest(rank) => state.latest = Some(rank),
                CoordinateOp::ClearIfCurrent(if_current) => {
                    if state.latest.is_some_and(|rank| rank.id == if_current) {
                        state.latest = None;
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
        Ok(state)
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, CacheError> {
        if let Some((_, marked)) = self
            .overlay
            .pending
            .lock()
            .expect("cache pending lock poisoned")
            .deletions
            .get(&(*id, *author))
        {
            return Ok(*marked);
        }
        self.backend
            .is_deleted(id, author)
            .map_err(|error| CacheError(error.to_string()))
    }

    fn count(&self) -> Result<u64, CacheError> {
        self.backend
            .count()
            .map_err(|error| CacheError(error.to_string()))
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

    fn write(&self, changes: &[EventChange]) {
        let mut changes = changes.iter().cloned().filter_map(|mut change| {
            if change
                .event
                .as_ref()
                .is_some_and(|e| is_ephemeral(e.event.kind))
            {
                change.event = None;
            }
            (change.event.is_some()
                || !change.deletes.is_empty()
                || !change.replaces.is_empty()
                || !change.mark_deleted.is_empty())
            .then_some(change)
        });
        let Some(first) = changes.next() else {
            return;
        };
        let write = match changes.next() {
            Some(second) => Write::Batch([first, second].into_iter().chain(changes).collect()),
            None => Write::Change(first),
        };
        self.submit(write);
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) {
        self.submit(Write::Stop {
            stopped: stopped.clone(),
            unmark: unmark.to_vec(),
        });
    }

    fn flush(&self) {
        EventStore::flush(self);
    }
}

#[cfg(feature = "uniffi")]
mod uniffi;
#[cfg(feature = "uniffi")]
pub use uniffi::AnyEventCache;
#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();
