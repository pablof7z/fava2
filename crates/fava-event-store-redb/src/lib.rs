//! redb implementation of the two-door Events storage contract.

use std::fmt;
use std::path::Path;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, EventsSnapshot,
    decode_events_snapshot, encode_events_snapshot,
};
use redb::{Database, Durability, ReadableDatabase, TableDefinition};

/// redb table containing the single durable Events snapshot.
const STATE: TableDefinition<&str, &[u8]> = TableDefinition::new("events-state");
/// Key of the current complete Events snapshot in [`STATE`].
const KEY: &str = "current";

/// Failure produced by the redb Events storage adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedbEventStoreError(String);

impl RedbEventStoreError {
    fn new(error: impl fmt::Display) -> Self {
        Self(format!("redb event store: {error}"))
    }
}

impl fmt::Display for RedbEventStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RedbEventStoreError {}

/// A durable EventStore. Each committed Events level is one immediately
/// durable redb value; Events, not this store, decides its semantic contents.
///
/// Clones share one retained decoded current level. Reading clones its indexes
/// and metadata while sharing immutable event payloads; committing installs the
/// exact Events-produced next level only after durable success. Indeterminate
/// writes invalidate that retained level and force the next read back to redb.
/// Old snapshots retain their own values, never this store or its database lock.
#[derive(Clone)]
pub struct RedbEventStore {
    database: Arc<Database>,
    current: Arc<Mutex<Option<EventsSnapshot>>>,
    change_limit: usize,
    #[cfg(test)]
    decodes: Arc<AtomicUsize>,
}

impl RedbEventStore {
    /// Creates an initialized durable Events store at `path`.
    ///
    /// # Arguments
    ///
    /// * `path` - database file to create
    pub fn create(path: impl AsRef<Path>) -> Result<Self, RedbEventStoreError> {
        let database = Database::create(path).map_err(RedbEventStoreError::new)?;
        let store = Self {
            database: Arc::new(database),
            current: Arc::new(Mutex::new(None)),
            change_limit: 256,
            #[cfg(test)]
            decodes: Arc::new(AtomicUsize::new(0)),
        };
        store.create_table()?;
        Ok(store)
    }

    /// Opens an existing initialized durable Events store.
    ///
    /// # Arguments
    ///
    /// * `path` - database file previously created by [`Self::create`]
    pub fn open(path: impl AsRef<Path>) -> Result<Self, RedbEventStoreError> {
        let database = Database::open(path).map_err(RedbEventStoreError::new)?;
        let store = Self {
            database: Arc::new(database),
            current: Arc::new(Mutex::new(None)),
            change_limit: 256,
            #[cfg(test)]
            decodes: Arc::new(AtomicUsize::new(0)),
        };
        store.require_table()?;
        Ok(store)
    }

    /// Sets the number of recent change descriptions retained after each commit.
    ///
    /// Canonical event facts are never evicted by this setting.
    ///
    /// # Arguments
    ///
    /// * `change_limit` - maximum retained transition descriptions
    pub fn with_change_limit(mut self, change_limit: usize) -> Self {
        self.change_limit = change_limit;
        self
    }

    fn create_table(&self) -> Result<(), RedbEventStoreError> {
        let mut write = self
            .database
            .begin_write()
            .map_err(RedbEventStoreError::new)?;
        write
            .set_durability(Durability::Immediate)
            .map_err(RedbEventStoreError::new)?;
        {
            let _ = write.open_table(STATE).map_err(RedbEventStoreError::new)?;
        }
        write.commit().map_err(RedbEventStoreError::new)
    }

    fn require_table(&self) -> Result<(), RedbEventStoreError> {
        let read = self
            .database
            .begin_read()
            .map_err(RedbEventStoreError::new)?;
        let _ = read.open_table(STATE).map_err(RedbEventStoreError::new)?;
        Ok(())
    }

    fn decode(&self, bytes: Option<&[u8]>) -> Result<EventsSnapshot, RedbEventStoreError> {
        #[cfg(test)]
        if bytes.is_some() {
            self.decodes.fetch_add(1, Ordering::Relaxed);
        }
        bytes.map_or_else(
            || Ok(EventsSnapshot::default()),
            |bytes| decode_events_snapshot(bytes).map_err(RedbEventStoreError::new),
        )
    }

    fn current_level(&self) -> Result<MutexGuard<'_, Option<EventsSnapshot>>, RedbEventStoreError> {
        let mut current = self
            .current
            .lock()
            .map_err(|error| RedbEventStoreError::new(error.to_string()))?;
        if current.is_none() {
            let read = self
                .database
                .begin_read()
                .map_err(RedbEventStoreError::new)?;
            let table = read.open_table(STATE).map_err(RedbEventStoreError::new)?;
            let value = table.get(KEY).map_err(RedbEventStoreError::new)?;
            *current = Some(self.decode(value.as_ref().map(|value| value.value()))?);
        }
        Ok(current)
    }

    fn commit_bytes(&self, bytes: &[u8]) -> Result<(), RedbEventStoreError> {
        let mut write = self
            .database
            .begin_write()
            .map_err(RedbEventStoreError::new)?;
        write
            .set_durability(Durability::Immediate)
            .map_err(RedbEventStoreError::new)?;
        {
            let mut table = write.open_table(STATE).map_err(RedbEventStoreError::new)?;
            table.insert(KEY, bytes).map_err(RedbEventStoreError::new)?;
        }
        write.commit().map_err(RedbEventStoreError::new)
    }
}

impl EventStore for RedbEventStore {
    type Error = RedbEventStoreError;

    /// Reads the complete durable Events level.
    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        let current = self.current_level()?;
        Ok(current.as_ref().expect("current level was loaded").clone())
    }

    /// Runs one conditional Events transition and durably commits its next level.
    ///
    /// # Arguments
    ///
    /// * `decide` - semantic transition selected from the current Events level
    fn transact<T>(
        &self,
        decide: impl FnOnce(&EventsSnapshot) -> EventStoreDecision<T>,
    ) -> Result<T, EventStoreTransactionError<Self::Error>> {
        // This lock spans decision, physical commit and current-level install.
        // Direct store calls and distinct Events owners sharing a clone family
        // therefore decide against the same serialized durable history.
        let mut current = self
            .current_level()
            .map_err(EventStoreTransactionError::Indeterminate)?;
        let level = current.as_ref().expect("current level was loaded");
        match decide(level) {
            EventStoreDecision::NoChange(output) => Ok(output),
            EventStoreDecision::Commit { mutation, output } => {
                let mut next = (*mutation).into_snapshot();
                assert_eq!(
                    next.revision().get(),
                    level.revision().get() + 1,
                    "Events mutation must advance exactly one revision"
                );
                next.retain_changes(self.change_limit);
                let bytes = encode_events_snapshot(&next).map_err(|error| {
                    EventStoreTransactionError::NotCommitted(RedbEventStoreError::new(error))
                })?;
                if let Err(error) = self.commit_bytes(&bytes) {
                    // Neither the prior level nor the candidate is known to be
                    // durable after an ambiguous physical failure.
                    *current = None;
                    return Err(EventStoreTransactionError::Indeterminate(error));
                }
                *current = Some(next);
                Ok(output)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier, Mutex};
    use std::time::{SystemTime, UNIX_EPOCH};

    use fava_events::{
        AcceptanceError, ChangesSince, EventStore, EventStoreDecision, Events, ManualClock,
        RelayUrl, Revision,
    };
    use fava_queries::Query;
    use fava_subscriptions::Subscriptions;
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp};
    use redb::{Database, ReadableDatabase, StorageBackend, backends::FileBackend};

    use super::RedbEventStore;

    fn path(label: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "fava-events-{label}-{}.redb",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn opening_an_uninitialized_database_never_creates_a_table() {
        let path = path("uninitialized");
        drop(Database::create(&path).unwrap());

        assert!(RedbEventStore::open(&path).is_err());
        assert!(RedbEventStore::open(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn current_reads_and_overlapping_queries_share_one_decoded_payload() {
        let path = path("shared-payload");
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let alice = Keys::generate();
        let bob = Keys::generate();
        let alice_event = EventBuilder::new(Kind::Metadata, "Alice")
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&alice)
            .unwrap();
        let bob_event = EventBuilder::new(Kind::Metadata, "Bob")
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&bob)
            .unwrap();
        let events =
            Events::with_clock(RedbEventStore::create(&path).unwrap(), clock.clone()).unwrap();
        events.accept(alice_event.clone(), None).unwrap();
        events.accept(bob_event, None).unwrap();
        drop(events);

        let store = RedbEventStore::open(&path).unwrap();
        let events = Events::with_clock(store.clone(), clock).unwrap();
        let subscriptions = Subscriptions::new(events.clone());
        let alice_query = Query::events([Filter::new()
            .kind(Kind::Metadata)
            .author(alice.public_key())]);
        let first = subscriptions.subscribe(alice_query.clone()).unwrap();
        let second = subscriptions.subscribe(alice_query).unwrap();
        let overlapping = subscriptions
            .subscribe(Query::events([Filter::new()
                .kind(Kind::Metadata)
                .authors([alice.public_key(), bob.public_key()])]))
            .unwrap();
        let payload = first.snapshot().accepted().values()[0].value_arc();
        let same_query_payload = second.snapshot().accepted().values()[0].value_arc();
        let overlapping_level = overlapping.snapshot();
        let overlapping_payload = overlapping_level
            .accepted()
            .values()
            .iter()
            .find(|value| value.value().id == alice_event.id)
            .unwrap()
            .value_arc();
        let mut pointers = std::collections::BTreeSet::from([
            Arc::as_ptr(&payload) as usize,
            Arc::as_ptr(&same_query_payload) as usize,
            Arc::as_ptr(&overlapping_payload) as usize,
        ]);
        let mut retained_records = Vec::new();
        for _ in 0..32 {
            let record = store.read().unwrap().record(&alice_event.id).unwrap();
            pointers.insert(Arc::as_ptr(&record.event_arc()) as usize);
            retained_records.push(record);
        }
        eprintln!(
            "Redb shared-read witness: {} full decodes, {} distinct Alice payload pointers",
            store.decodes.load(Ordering::Relaxed),
            pointers.len()
        );
        assert!(Arc::ptr_eq(&payload, &same_query_payload));
        assert!(Arc::ptr_eq(&payload, &overlapping_payload));
        assert_eq!(pointers.len(), 1);
        assert_eq!(store.decodes.load(Ordering::Relaxed), 1);
        assert_eq!(first.snapshot().accepted().values().len(), 1);
        assert_eq!(overlapping_level.accepted().values().len(), 2);

        let mut first_changes = first.live();
        let mut overlapping_changes = overlapping.live();
        let replacement = EventBuilder::new(Kind::Metadata, "Alice updated")
            .custom_created_at(Timestamp::from_secs(102))
            .finalize(&alice)
            .unwrap();
        let accepted = events.accept(replacement.clone(), None).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while first.snapshot().accepted().values()[0].value().id != replacement.id {
                first_changes.changed().await.unwrap();
            }
            while !overlapping
                .snapshot()
                .accepted()
                .values()
                .iter()
                .any(|value| value.value().id == replacement.id)
            {
                overlapping_changes.changed().await.unwrap();
            }
        })
        .await
        .expect("public overlapping queries did not observe the committed replacement");
        let updated = first.snapshot().accepted().values()[0].value_arc();
        let broad_updated = overlapping
            .snapshot()
            .accepted()
            .values()
            .iter()
            .find(|value| value.value().id == replacement.id)
            .unwrap()
            .value_arc();
        assert!(Arc::ptr_eq(&updated, &broad_updated));
        assert!(Arc::ptr_eq(&updated, &accepted.event_arc()));
        assert_eq!(payload.as_ref(), &alice_event);
        assert_eq!(store.decodes.load(Ordering::Relaxed), 1);
        drop(first_changes);
        drop(overlapping_changes);
        drop(first);
        drop(second);
        drop(overlapping);
        drop(subscriptions);
        drop(events);
        drop(store);
        assert_eq!(payload.as_ref(), &alice_event);
        // Value snapshots, unlike store owners, do not retain the database lock.
        drop(RedbEventStore::open(&path).unwrap());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn store_clones_serialize_commits_without_redecoding_unchanged_payloads() {
        let path = path("clone-commits");
        let store = RedbEventStore::create(&path).unwrap();
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let first_owner = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let second_owner = Events::with_clock(store.clone(), clock).unwrap();
        let first = EventBuilder::new(Kind::TextNote, "first")
            .finalize(&Keys::generate())
            .unwrap();
        let second = EventBuilder::new(Kind::TextNote, "second")
            .finalize(&Keys::generate())
            .unwrap();
        let barrier = Arc::new(Barrier::new(3));
        let first_barrier = barrier.clone();
        let first_task = std::thread::spawn(move || {
            first_barrier.wait();
            first_owner.accept(first, None).unwrap()
        });
        let second_barrier = barrier.clone();
        let second_task = std::thread::spawn(move || {
            second_barrier.wait();
            second_owner.accept(second, None).unwrap()
        });
        barrier.wait();
        let first = first_task.join().unwrap();
        let second = second_task.join().unwrap();
        let read = store.read().unwrap();
        assert_eq!(read.revision().get(), 2);
        assert_eq!(read.accepted_len(), 2);
        for record in [&first, &second] {
            let current = read.record(&record.event().id).unwrap();
            assert!(Arc::ptr_eq(&record.event_arc(), &current.event_arc()));
        }
        let direct = store
            .clone()
            .transact(|current| {
                EventStoreDecision::NoChange(current.record(&first.event().id).unwrap())
            })
            .unwrap();
        assert!(Arc::ptr_eq(&first.event_arc(), &direct.event_arc()));
        assert_eq!(store.decodes.load(Ordering::Relaxed), 0);
        drop(store);
        drop(RedbEventStore::open(&path).unwrap());
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn current_level_replacement_preserves_old_values_occurrences_and_membership() {
        let path = path("old-snapshots");
        let store = RedbEventStore::create(&path).unwrap().with_change_limit(1);
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let events = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let other = Events::with_clock(store.clone(), clock.clone()).unwrap();
        let keys = Keys::generate();
        let relay1: RelayUrl = "wss://one.example".parse().unwrap();
        let relay2: RelayUrl = "wss://two.example".parse().unwrap();
        let alice = EventBuilder::new(Kind::Metadata, "Alice before")
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&keys)
            .unwrap();
        let accepted = events.accept(alice.clone(), Some(relay1.clone())).unwrap();
        let old = events.current().unwrap();
        other.accept(alice.clone(), Some(relay2.clone())).unwrap();
        let new_occurrences = store.read().unwrap().record(&alice.id).unwrap();
        assert!(Arc::ptr_eq(
            &accepted.event_arc(),
            &new_occurrences.event_arc()
        ));
        assert_eq!(old.record(&alice.id).unwrap().occurrences().len(), 1);
        assert_eq!(new_occurrences.occurrences().len(), 2);

        let replacement = EventBuilder::new(Kind::Metadata, "Alice after")
            .custom_created_at(Timestamp::from_secs(102))
            .finalize(&keys)
            .unwrap();
        events.accept(replacement.clone(), None).unwrap();
        let metadata = [Filter::new().kind(Kind::Metadata)];
        assert_eq!(old.query(&metadata, None)[0].event().id, alice.id);
        let before_delete = store.read().unwrap();
        assert_eq!(
            before_delete.query(&metadata, None)[0].event().id,
            replacement.id
        );
        events
            .accept(
                EventBuilder::new(Kind::EventDeletion, "")
                    .tag(Tag::parse(["e", &replacement.id.to_string()]).unwrap())
                    .finalize(&keys)
                    .unwrap(),
                None,
            )
            .unwrap();
        assert!(store.read().unwrap().query(&metadata, None).is_empty());
        assert_eq!(
            before_delete.query(&metadata, None)[0].event().id,
            replacement.id
        );

        let expiring = EventBuilder::new(Kind::TextNote, "expires")
            .tag(Tag::parse(["expiration", "103"]).unwrap())
            .custom_created_at(Timestamp::from_secs(102))
            .finalize(&keys)
            .unwrap();
        events.accept(expiring.clone(), None).unwrap();
        let before_expiry = events.current().unwrap();
        let mut changes = events.subscribe_changes();
        clock.set(Timestamp::from_secs(103));
        let filter = [Filter::new().id(expiring.id)];
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !store.read().unwrap().query(&filter, None).is_empty() {
                changes.changed().await.unwrap();
            }
        })
        .await
        .expect("expiry transition did not replace the shared current level");
        assert_eq!(before_expiry.query(&filter, None).len(), 1);
        assert_eq!(store.decodes.load(Ordering::Relaxed), 0);
        drop(other);
        drop(events);
        drop(store);
        let reopened = RedbEventStore::open(&path).unwrap();
        assert!(reopened.read().unwrap().query(&metadata, None).is_empty());
        assert!(reopened.read().unwrap().query(&filter, None).is_empty());
        assert_eq!(old.query(&metadata, None)[0].event(), &alice);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[derive(Debug)]
    struct FailingSync {
        file: FileBackend,
        fail_next: Arc<AtomicBool>,
    }

    impl StorageBackend for FailingSync {
        fn len(&self) -> std::io::Result<u64> {
            self.file.len()
        }

        fn read(&self, offset: u64, out: &mut [u8]) -> std::io::Result<()> {
            self.file.read(offset, out)
        }

        fn set_len(&self, len: u64) -> std::io::Result<()> {
            self.file.set_len(len)
        }

        fn write(&self, offset: u64, data: &[u8]) -> std::io::Result<()> {
            self.file.write(offset, data)
        }

        fn sync_data(&self) -> std::io::Result<()> {
            if self.fail_next.swap(false, Ordering::SeqCst) {
                return Err(std::io::Error::other("injected physical redb sync failure"));
            }
            self.file.sync_data()
        }

        fn close(&self) -> std::io::Result<()> {
            self.file.close()
        }
    }

    #[tokio::test]
    async fn physical_commit_failure_invalidates_retained_current_truth() {
        let path = path("sync-failure");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let fail_next = Arc::new(AtomicBool::new(false));
        let database = Database::builder()
            .create_with_backend(FailingSync {
                file: FileBackend::new(file).unwrap(),
                fail_next: fail_next.clone(),
            })
            .unwrap();
        let store = RedbEventStore {
            database: Arc::new(database),
            current: Arc::new(Mutex::new(None)),
            change_limit: 256,
            decodes: Arc::new(AtomicUsize::new(0)),
        };
        store.create_table().unwrap();
        let events = Events::new(store.clone()).unwrap();
        let first = EventBuilder::new(Kind::TextNote, "proven durable")
            .finalize(&Keys::generate())
            .unwrap();
        events.accept(first.clone(), None).unwrap();
        let before = store.read().unwrap();
        fail_next.store(true, Ordering::SeqCst);
        let candidate = EventBuilder::new(Kind::TextNote, "indeterminate")
            .finalize(&Keys::generate())
            .unwrap();
        assert!(matches!(
            events.accept(candidate, None),
            Err(AcceptanceError::Indeterminate(_))
        ));
        // Events reconciles an indeterminate store result by rereading. This
        // backend permits that read: prove it decoded the authoritative redb
        // level, not the retained old level or the uncommitted candidate.
        assert_eq!(store.decodes.load(Ordering::Relaxed), 1);
        let reconciled = store.clone().read().unwrap();
        assert!(!Arc::ptr_eq(
            &before.record(&first.id).unwrap().event_arc(),
            &reconciled.record(&first.id).unwrap().event_arc()
        ));
        let disk = {
            let read = store.database.begin_read().unwrap();
            let table = read.open_table(super::STATE).unwrap();
            let bytes = table.get(super::KEY).unwrap().unwrap();
            fava_events::decode_events_snapshot(bytes.value()).unwrap()
        };
        assert_eq!(reconciled.revision(), disk.revision());
        assert_eq!(
            reconciled.query(&[Filter::new()], None),
            disk.query(&[Filter::new()], None)
        );
        assert_eq!(before.record(&first.id).unwrap().event(), &first);
        drop(events);
        drop(store);
        let reopened = RedbEventStore::open(&path).unwrap();
        assert_eq!(
            reopened.read().unwrap().record(&first.id).unwrap().event(),
            &first
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn restart_retains_accepted_events_and_reinstalls_expiry() {
        let path = path("restart");
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "durable")
            .tag(Tag::parse(["expiration", "102"]).unwrap())
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&keys)
            .unwrap();
        let events =
            Events::with_clock(RedbEventStore::create(&path).unwrap(), clock.clone()).unwrap();
        events.accept(event.clone(), None).unwrap();
        drop(events);

        let reopened =
            Events::with_clock(RedbEventStore::open(&path).unwrap(), clock.clone()).unwrap();
        assert_eq!(
            reopened
                .current()
                .unwrap()
                .record(&event.id)
                .unwrap()
                .event(),
            &event
        );
        assert_eq!(reopened.current().unwrap().revision().get(), 1);
        clock.set(Timestamp::from_secs(102));
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(reopened.current().unwrap().accepted_len(), 1);
        assert_eq!(reopened.current().unwrap().visible_len(), 0);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn restart_preserves_lifecycle_occurrences_and_bounded_changes() {
        let path = path("lifecycle");
        let clock = ManualClock::new(Timestamp::from_secs(100));
        let keys = Keys::generate();
        let relay = RelayUrl::parse("wss://one.example").unwrap();
        let first = EventBuilder::new(Kind::Metadata, "first")
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&keys)
            .unwrap();
        let replacement = EventBuilder::new(Kind::Metadata, "replacement")
            .custom_created_at(Timestamp::from_secs(102))
            .finalize(&keys)
            .unwrap();
        let deletion = EventBuilder::new(Kind::EventDeletion, "")
            .tag(Tag::parse(["e", &replacement.id.to_string()]).unwrap())
            .custom_created_at(Timestamp::from_secs(103))
            .finalize(&keys)
            .unwrap();
        let events = Events::with_clock(
            RedbEventStore::create(&path).unwrap().with_change_limit(1),
            clock.clone(),
        )
        .unwrap();
        events.accept(first.clone(), Some(relay.clone())).unwrap();
        events.accept(replacement.clone(), None).unwrap();
        events.accept(deletion, None).unwrap();
        drop(events);

        let reopened = Events::with_clock(RedbEventStore::open(&path).unwrap(), clock).unwrap();
        let snapshot = reopened.current().unwrap();
        assert_eq!(
            snapshot.record(&first.id).unwrap().occurrences(),
            &std::collections::BTreeSet::from([relay])
        );
        assert!(
            snapshot
                .query(&[Filter::new().kind(Kind::Metadata)], None)
                .is_empty()
        );
        assert_eq!(
            snapshot.changes_since(Revision::INITIAL),
            ChangesSince::SnapshotRequired
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn offline_restart_exposes_current_query_state_without_relay_activity() {
        let path = path("offline-query");
        let keys = Keys::generate();
        let event = EventBuilder::new(Kind::TextNote, "available offline")
            .custom_created_at(Timestamp::from_secs(101))
            .finalize(&keys)
            .unwrap();
        let events = Events::with_clock(
            RedbEventStore::create(&path).unwrap(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        events.accept(event.clone(), None).unwrap();
        drop(events);

        let reopened = Events::with_clock(
            RedbEventStore::open(&path).unwrap(),
            ManualClock::new(Timestamp::from_secs(100)),
        )
        .unwrap();
        let subscriptions = Subscriptions::new(reopened);
        let query = subscriptions
            .subscribe(Query::events([Filter::new().kind(Kind::TextNote)]))
            .unwrap();

        assert_eq!(query.snapshot().accepted().values().len(), 1);
        assert_eq!(query.snapshot().accepted().values()[0].value(), &event);
        assert!(subscriptions.read_demand().is_empty());
        drop(query);
        drop(subscriptions);
        std::fs::remove_file(path).unwrap();
    }
}
