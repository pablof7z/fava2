//! redb implementation of the two-door Events storage contract.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use fava_events::{
    EventStore, EventStoreDecision, EventStoreTransactionError, EventsSnapshot,
    decode_events_snapshot, encode_events_snapshot,
};
use redb::{Database, Durability, ReadableDatabase, ReadableTable, TableDefinition};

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
#[derive(Clone)]
pub struct RedbEventStore {
    database: Arc<Database>,
    change_limit: usize,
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
            change_limit: 256,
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
            change_limit: 256,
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

    fn decode(bytes: Option<&[u8]>) -> Result<EventsSnapshot, RedbEventStoreError> {
        bytes.map_or_else(
            || Ok(EventsSnapshot::default()),
            |bytes| decode_events_snapshot(bytes).map_err(RedbEventStoreError::new),
        )
    }
}

impl EventStore for RedbEventStore {
    type Error = RedbEventStoreError;

    /// Reads the complete durable Events level.
    fn read(&self) -> Result<EventsSnapshot, Self::Error> {
        let read = self
            .database
            .begin_read()
            .map_err(RedbEventStoreError::new)?;
        let table = read.open_table(STATE).map_err(RedbEventStoreError::new)?;
        let value = table.get(KEY).map_err(RedbEventStoreError::new)?;
        Self::decode(value.as_ref().map(|value| value.value()))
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
        let mut write = self.database.begin_write().map_err(|error| {
            EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
        })?;
        write
            .set_durability(Durability::Immediate)
            .map_err(|error| {
                EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
            })?;
        let mut table = write.open_table(STATE).map_err(|error| {
            EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
        })?;
        let current = Self::decode(
            table
                .get(KEY)
                .map_err(|error| {
                    EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
                })?
                .as_ref()
                .map(|value| value.value()),
        )
        .map_err(EventStoreTransactionError::Indeterminate)?;
        match decide(&current) {
            EventStoreDecision::NoChange(output) => Ok(output),
            EventStoreDecision::Commit { mutation, output } => {
                let mut next = (*mutation).into_snapshot();
                assert_eq!(
                    next.revision().get(),
                    current.revision().get() + 1,
                    "Events mutation must advance exactly one revision"
                );
                next.retain_changes(self.change_limit);
                let bytes = encode_events_snapshot(&next).map_err(|error| {
                    EventStoreTransactionError::NotCommitted(RedbEventStoreError::new(error))
                })?;
                table.insert(KEY, bytes.as_slice()).map_err(|error| {
                    EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
                })?;
                drop(table);
                write.commit().map_err(|error| {
                    EventStoreTransactionError::Indeterminate(RedbEventStoreError::new(error))
                })?;
                Ok(output)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use fava_events::{ChangesSince, Events, ManualClock, RelayUrl, Revision};
    use fava_queries::Query;
    use fava_subscriptions::Subscriptions;
    use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Tag, Timestamp};
    use redb::Database;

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
