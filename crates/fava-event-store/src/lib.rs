//! Cache-local read visibility over physical event storage.
#![doc = include_str!("../README.md")]

use fava_event_model::{EventRecord, Names, Supporting, matches_filter, merge_record, supersedes};
use nostr::prelude::{EventId, Filter};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

/// Physical operations; relationship facts are supplied, never inferred from body-write order.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;
    fn write(&self, records: &[EventRecord], support: &Supporting) -> Result<(), Self::Error>;
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error>;
    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error>;
    fn count(&self) -> Result<u64, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error>;
}

pub trait EventCache: Send + Sync {
    fn read(&self, filters: &[Filter]) -> CacheRead;
    fn support(&self, names: &Names) -> Supporting;
    fn persist(&self, write: CacheWrite);
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheRead {
    pub records: Vec<EventRecord>,
    pub support: Supporting,
}

/// Supersession updates facts, not removals; backend retention owns body availability.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheWrite {
    pub records: Vec<EventRecord>,
    pub support: Supporting,
    pub removed: BTreeSet<EventId>,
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

/// Unflushed inputs are readable inside the cache; physical writes stay off the producer.
pub struct EventStore<B> {
    backend: B,
    sender: mpsc::Sender<Arc<CacheWrite>>,
    pending: Arc<Mutex<VecDeque<Arc<CacheWrite>>>>,
    status: Arc<Status>,
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventStore<B> {
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel::<Arc<CacheWrite>>();
        let pending = Arc::new(Mutex::new(VecDeque::new()));
        let status = Arc::new(Status::default());
        std::thread::spawn({
            let backend = backend.clone();
            let pending = Arc::clone(&pending);
            let status = Arc::clone(&status);
            move || {
                for write in receiver {
                    let result = backend
                        .write(&write.records, &write.support)
                        .and_then(|()| backend.remove(&write.removed));
                    if result.is_err() {
                        status.write_failures.fetch_add(1, Ordering::Relaxed);
                    }
                    pending
                        .lock()
                        .expect("cache pending lock poisoned")
                        .pop_front();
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
    fn pending(&self) -> Vec<Arc<CacheWrite>> {
        self.pending
            .lock()
            .expect("cache pending lock poisoned")
            .iter()
            .cloned()
            .collect()
    }
}

impl<B: Clone> Clone for EventStore<B> {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            sender: self.sender.clone(),
            pending: Arc::clone(&self.pending),
            status: Arc::clone(&self.status),
        }
    }
}

impl<B: StoreBackend + Clone + Send + Sync + 'static> EventCache for EventStore<B> {
    fn read(&self, filters: &[Filter]) -> CacheRead {
        let Ok(records) = self.backend.read(filters) else {
            self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            return CacheRead::default();
        };
        let pending = self.pending();
        let mut records: BTreeMap<_, _> = records.into_iter().map(|r| (r.id(), r)).collect();
        for write in &pending {
            for record in &write.records {
                if filters
                    .iter()
                    .any(|filter| matches_filter(record.event(), filter))
                {
                    records
                        .entry(record.id())
                        .and_modify(|held| merge_record(held, record))
                        .or_insert_with(|| record.clone());
                }
            }
            records.retain(|id, _| !write.removed.contains(id));
        }
        let names = Names {
            ids: BTreeSet::new(),
            addresses: records
                .values()
                .filter_map(|r| r.event().coordinate())
                .collect(),
        };
        let Ok(mut support) = self.backend.read_named(&names) else {
            self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            return CacheRead::default();
        };
        for write in &pending {
            merge_support(&mut support, &write.support);
        }
        CacheRead {
            records: records.into_values().collect(),
            support,
        }
    }
    fn support(&self, names: &Names) -> Supporting {
        let Ok(mut support) = self.backend.read_named(names) else {
            self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            return Supporting::default();
        };
        for write in self.pending() {
            merge_support(&mut support, &write.support);
            for record in &write.records {
                if names.ids.contains(&record.id()) {
                    let mut held = support
                        .events
                        .get(&record.id())
                        .map(|event| {
                            EventRecord::new(
                                Arc::clone(event),
                                support
                                    .relays
                                    .get(&record.id())
                                    .cloned()
                                    .unwrap_or_default(),
                            )
                        })
                        .unwrap_or_else(|| record.clone());
                    merge_record(&mut held, record);
                    support.events.insert(record.id(), Arc::clone(held.event()));
                    support.relays.insert(record.id(), held.relays().clone());
                }
            }
            support.events.retain(|id, _| !write.removed.contains(id));
            support.relays.retain(|id, _| !write.removed.contains(id));
        }
        support
    }
    fn persist(&self, write: CacheWrite) {
        let write = Arc::new(write);
        let mut pending = self.pending.lock().expect("cache pending lock poisoned");
        pending.push_back(Arc::clone(&write));
        let _ = self.sender.send(write);
    }
}

/// Merge already-decided facts without regressing a known coordinate winner.
pub fn merge_support(held: &mut Supporting, incoming: &Supporting) {
    for (id, event) in &incoming.events {
        held.events.insert(*id, Arc::clone(event));
    }
    for (id, relays) in &incoming.relays {
        let known = held.relays.entry(*id).or_default();
        for (relay, at) in relays {
            known
                .entry(relay.clone())
                .and_modify(|old| {
                    if at > old {
                        *old = *at;
                    }
                })
                .or_insert(*at);
        }
    }
    for deletion in &incoming.deletions {
        if !held.deletions.iter().any(|known| known.id == deletion.id) {
            held.deletions.push(Arc::clone(deletion));
        }
    }
    for (coordinate, event) in &incoming.newest {
        held.newest
            .entry(coordinate.clone())
            .and_modify(|known| {
                if supersedes(event, known) {
                    *known = Arc::clone(event);
                }
            })
            .or_insert_with(|| Arc::clone(event));
    }
}
