//! Physical storage of event records and their support facts.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::error::Error;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};

use fava_event_model::{EventRecord, Names, Source, Supporting};
use nostr::prelude::{EventId, Filter};

/// The physical operations an event-cache adapter provides.
pub trait StoreBackend {
    type Error: Error + Send + Sync + 'static;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error>;
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error>;
    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error>;
    fn count(&self) -> Result<u64, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error>;
}

/// The cache path Events can use without taking ownership of physical storage.
pub trait EventCache: Source {
    /// Reads one complete cache contribution for a selection. Candidate bodies
    /// and relay facts come from the candidate read; support only supplies
    /// what candidates cannot: deletion facts and coordinate winners.
    fn read(&self, filters: &[Filter]) -> CacheRead;

    /// Queues Events' already-decided records and retirements for physical storage.
    fn persist(&self, records: Vec<EventRecord>, retired: BTreeSet<EventId>);
}

/// Candidate records and supporting facts from one complete cache read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheRead {
    pub records: Vec<EventRecord>,
    pub support: Supporting,
}

/// Owner-local visibility of physical cache failures.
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

enum Write {
    Records {
        records: Vec<EventRecord>,
        retired: BTreeSet<EventId>,
    },
}

/// A concrete cache runtime over one physical backend.
///
/// Reads are synchronous source operations. Physical writes run in submission
/// order and never hold up the event owner.
pub struct EventStore<B> {
    backend: B,
    sender: mpsc::Sender<Write>,
    status: Arc<Status>,
}

impl<B> EventStore<B>
where
    B: StoreBackend + Clone + Send + Sync + 'static,
{
    pub fn new(backend: B) -> Self {
        let (sender, receiver) = mpsc::channel();
        let status = Arc::new(Status::default());
        std::thread::spawn({
            let backend = backend.clone();
            let status = Arc::clone(&status);
            move || worker(backend, receiver, status)
        });
        Self {
            backend,
            sender,
            status,
        }
    }

    pub fn status(&self) -> EventStoreStatus {
        EventStoreStatus {
            read_failures: self.status.read_failures.load(Ordering::Relaxed),
            write_failures: self.status.write_failures.load(Ordering::Relaxed),
        }
    }
}

impl<B> Clone for EventStore<B>
where
    B: Clone,
{
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            sender: self.sender.clone(),
            status: Arc::clone(&self.status),
        }
    }
}

impl<B> Source for EventStore<B>
where
    B: StoreBackend + Clone + Send + Sync + 'static,
{
    fn select(&self, filters: &[Filter]) -> Vec<EventRecord> {
        self.backend.read(filters).unwrap_or_else(|_| {
            self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            Vec::new()
        })
    }

    fn support(&self, names: &Names) -> Supporting {
        self.backend.read_named(names).unwrap_or_else(|_| {
            self.status.read_failures.fetch_add(1, Ordering::Relaxed);
            Supporting::default()
        })
    }
}

impl<B> EventCache for EventStore<B>
where
    B: StoreBackend + Clone + Send + Sync + 'static,
{
    fn read(&self, filters: &[Filter]) -> CacheRead {
        let records = match self.backend.read(filters) {
            Ok(records) => records,
            Err(_) => {
                self.status.read_failures.fetch_add(1, Ordering::Relaxed);
                return CacheRead::default();
            }
        };
        let names = Names {
            ids: BTreeSet::new(),
            addresses: records
                .iter()
                .filter_map(|record| record.event().coordinate())
                .collect(),
        };
        let support = match self.backend.read_named(&names) {
            Ok(support) => support,
            Err(_) => {
                self.status.read_failures.fetch_add(1, Ordering::Relaxed);
                return CacheRead::default();
            }
        };
        CacheRead { records, support }
    }

    fn persist(&self, records: Vec<EventRecord>, retired: BTreeSet<EventId>) {
        let _ = self.sender.send(Write::Records { records, retired });
    }
}

fn worker<B>(backend: B, receiver: mpsc::Receiver<Write>, status: Arc<Status>)
where
    B: StoreBackend,
{
    for write in receiver {
        let Write::Records { records, retired } = write;
        if !records.is_empty() && backend.write(&records).is_err() {
            status.write_failures.fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if !retired.is_empty() && backend.remove(&retired).is_err() {
            status.write_failures.fetch_add(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fmt;
    use std::sync::Arc;
    use std::time::Duration;

    use fava_event_model::Event;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};

    #[derive(Clone, Debug)]
    struct Failed;

    impl fmt::Display for Failed {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("failed")
        }
    }

    impl Error for Failed {}

    #[derive(Clone)]
    struct FailingBackend;

    impl StoreBackend for FailingBackend {
        type Error = Failed;

        fn write(&self, _: &[EventRecord]) -> Result<(), Self::Error> {
            Err(Failed)
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            Err(Failed)
        }

        fn read_named(&self, _: &Names) -> Result<Supporting, Self::Error> {
            Err(Failed)
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Err(Failed)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Err(Failed)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Err(Failed)
        }
    }

    #[derive(Clone)]
    struct CandidateThenFailedSupport(EventRecord);

    impl StoreBackend for CandidateThenFailedSupport {
        type Error = Failed;

        fn write(&self, _: &[EventRecord]) -> Result<(), Self::Error> {
            Err(Failed)
        }

        fn read(&self, _: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            Ok(vec![self.0.clone()])
        }

        fn read_named(&self, _: &Names) -> Result<Supporting, Self::Error> {
            Err(Failed)
        }

        fn count(&self) -> Result<u64, Self::Error> {
            Err(Failed)
        }

        fn contains(&self, _: &EventId) -> Result<bool, Self::Error> {
            Err(Failed)
        }

        fn remove(&self, _: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            Err(Failed)
        }
    }

    #[test]
    fn failed_reads_are_empty_and_only_change_cache_status() {
        let store = EventStore::new(FailingBackend);

        assert!(store.select(&[Filter::new()]).is_empty());
        assert_eq!(store.support(&Names::default()), Supporting::default());
        assert_eq!(
            store.status(),
            EventStoreStatus {
                read_failures: 2,
                write_failures: 0,
            }
        );
    }

    #[test]
    fn a_failed_support_read_discards_its_candidate_read() {
        let event: Event = EventBuilder::new(Kind::TextNote, "")
            .custom_created_at(Timestamp::from_secs(1))
            .finalize(&Keys::generate())
            .unwrap()
            .into();
        let record = EventRecord::new(
            Arc::new(event),
            BTreeMap::from([(RelayUrl::parse("wss://relay.example").unwrap(), None)]),
        );
        let store = EventStore::new(CandidateThenFailedSupport(record));

        assert_eq!(store.read(&[Filter::new()]), CacheRead::default());
        assert_eq!(store.status().read_failures, 1);
    }

    #[test]
    fn failed_writes_only_change_cache_status() {
        let store = EventStore::new(FailingBackend);
        store.persist(
            Vec::new(),
            BTreeSet::from([EventId::from_byte_array([0; 32])]),
        );

        let deadline = std::time::Instant::now() + Duration::from_secs(1);
        while store.status().write_failures == 0 && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(store.status().write_failures, 1);
    }
}
