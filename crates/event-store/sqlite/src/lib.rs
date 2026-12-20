//! SQLite additive records and targeted coordinate/deletion metadata.
#![doc = include_str!("../README.md")]

mod records;
#[cfg(feature = "uniffi")]
mod uniffi;
mod values;

use fava_event_model::{
    CoordinateState, DeletionTarget, EventChange, EventRank, EventWithRelays, pointer,
};
use fava_event_store::StoreBackend;
use fava_primitives::{Coordinate, Event, EventId, FilterSnapshot, PublicKey};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::HashSet;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY,
    id BLOB NOT NULL UNIQUE,
    pubkey BLOB NOT NULL,
    created_at BLOB NOT NULL,
    kind INTEGER NOT NULL,
    content TEXT NOT NULL,
    sig BLOB,
    tags TEXT NOT NULL,
    expires_at BLOB
);
DROP INDEX IF EXISTS events_author_kind_time;
DROP INDEX IF EXISTS events_kind_time;
DROP INDEX IF EXISTS events_time;
CREATE INDEX IF NOT EXISTS events_author_kind_time_id ON events(pubkey, kind, created_at DESC, id ASC);
CREATE INDEX IF NOT EXISTS events_kind_time_id ON events(kind, created_at DESC, id ASC);
CREATE INDEX IF NOT EXISTS events_time_id ON events(created_at DESC, id ASC);
CREATE TABLE IF NOT EXISTS event_tags (
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    event_seq INTEGER NOT NULL,
    PRIMARY KEY(name, value, event_seq)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS event_relays (
    event_seq INTEGER NOT NULL REFERENCES events(seq) ON DELETE CASCADE,
    relay TEXT NOT NULL,
    PRIMARY KEY(event_seq, relay)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS coordinates (
    kind INTEGER NOT NULL,
    pubkey BLOB NOT NULL,
    identifier TEXT NOT NULL,
    latest_id BLOB,
    latest_at BLOB,
    deleted_before BLOB,
    PRIMARY KEY(kind, pubkey, identifier)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deleted_ids (
    event_id BLOB NOT NULL,
    author BLOB NOT NULL,
    PRIMARY KEY(event_id, author)
) WITHOUT ROWID;
"#;

#[derive(Debug)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Error), uniffi(flat_error))]
pub enum SqliteStoreError {
    Sqlite(rusqlite::Error),
}
impl fmt::Display for SqliteStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for SqliteStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(error) => Some(error),
        }
    }
}
impl From<rusqlite::Error> for SqliteStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

#[derive(Clone)]
pub struct SqliteStoreBackend {
    // The one writer.
    connection: Arc<Mutex<Connection>>,
    // Serves `read` and `latest`. A read-only connection when the journal is WAL, where reads do
    // not wait for the writer; otherwise the writer itself.
    reader: Arc<Mutex<Connection>>,
    // Exact compact marker keys, loaded once. Ordinary arrivals never read deletion events.
    deleted: Arc<RwLock<HashSet<(EventId, PublicKey)>>>,
}

impl SqliteStoreBackend {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteStoreError> {
        let path = path.as_ref();
        let connection = Connection::open(path)?;
        let journal: String =
            connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
        let wal = journal.eq_ignore_ascii_case("wal");
        if wal {
            connection.pragma_update(None, "synchronous", "NORMAL")?;
        }
        connection.execute_batch(SCHEMA)?;
        let mut deleted = HashSet::new();
        {
            let mut query = connection.prepare("SELECT event_id, author FROM deleted_ids")?;
            for row in query.query_map([], |row| {
                Ok((
                    values::blob(row, 0, |bytes| {
                        Ok(EventId::from_byte_array(bytes.try_into()?))
                    })?,
                    values::blob(row, 1, |bytes| {
                        Ok(PublicKey::from_byte_array(bytes.try_into()?))
                    })?,
                ))
            })? {
                deleted.insert(row?);
            }
        }
        let reader = if wal {
            let reader = Connection::open_with_flags(
                path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            Some(Arc::new(Mutex::new(reader)))
        } else {
            None
        };
        let connection = Arc::new(Mutex::new(connection));
        Ok(Self {
            reader: reader.unwrap_or_else(|| Arc::clone(&connection)),
            connection,
            deleted: Arc::new(RwLock::new(deleted)),
        })
    }
}

fn coordinate_state(
    connection: &Connection,
    coordinate: &Coordinate,
) -> Result<CoordinateState, SqliteStoreError> {
    let value = connection
        .query_row(
            "SELECT latest_id, latest_at, deleted_before FROM coordinates
             WHERE kind = ?1 AND pubkey = ?2 AND identifier = ?3",
            params![
                coordinate.kind,
                coordinate.public_key.as_bytes(),
                coordinate.identifier
            ],
            |row| {
                let latest = if matches!(row.get_ref(0)?, rusqlite::types::ValueRef::Null) {
                    None
                } else {
                    Some(EventRank {
                        id: values::blob(row, 0, |bytes| {
                            Ok(EventId::from_byte_array(bytes.try_into()?))
                        })?,
                        created_at: values::read_timestamp(row, 1)?,
                    })
                };
                Ok(CoordinateState {
                    latest,
                    deleted_before: values::optional_timestamp(row, 2)?,
                })
            },
        )
        .optional()?;
    Ok(value.unwrap_or_default())
}

impl StoreBackend for SqliteStoreBackend {
    type Error = SqliteStoreError;

    fn write(&self, changes: &[EventChange]) -> Result<(), Self::Error> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        let transaction = connection.transaction()?;
        for change in changes {
            if let Some(record) = &change.event {
                records::write(&transaction, record)?;
            }
            if let Some((coordinate, rank)) = pointer(change) {
                transaction
                    .prepare_cached(
                        "INSERT INTO coordinates (kind, pubkey, identifier, latest_id, latest_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(kind, pubkey, identifier) DO UPDATE SET
                 latest_id = excluded.latest_id, latest_at = excluded.latest_at",
                    )?
                    .execute(params![
                        coordinate.kind,
                        coordinate.public_key.as_bytes(),
                        coordinate.identifier,
                        rank.id.to_bytes(),
                        values::timestamp(rank.created_at)
                    ])?;
            }
            for deletion in &change.mark_deleted {
                match deletion {
                    DeletionTarget::Id { id, author } => {
                        transaction
                        .prepare_cached(
                            "INSERT OR IGNORE INTO deleted_ids (event_id, author) VALUES (?1, ?2)",
                        )?
                        .execute(params![id.as_bytes(), author.as_bytes()])?;
                    }
                    DeletionTarget::Coordinate { coordinate, before } => {
                        transaction
                            .prepare_cached(
                                "INSERT INTO coordinates (kind, pubkey, identifier, deleted_before)
                         VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(kind, pubkey, identifier) DO UPDATE SET
                         deleted_before = excluded.deleted_before
                         WHERE coordinates.deleted_before IS NULL
                            OR excluded.deleted_before > coordinates.deleted_before",
                            )?
                            .execute(params![
                                coordinate.kind,
                                coordinate.public_key.as_bytes(),
                                coordinate.identifier,
                                values::timestamp(*before)
                            ])?;
                    }
                }
            }
            for id in change.deletes.iter().chain(&change.replaces) {
                records::remove(&transaction, id)?;
            }
        }
        transaction.commit()?;
        let mut deleted = self
            .deleted
            .write()
            .expect("SQLite deletion index lock poisoned");
        for target in changes.iter().flat_map(|change| &change.mark_deleted) {
            if let DeletionTarget::Id { id, author } = target {
                deleted.insert((*id, *author));
            }
        }
        Ok(())
    }

    fn stop(&self, stopped: &Event, unmark: &[DeletionTarget]) -> Result<(), Self::Error> {
        let mut connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        let transaction = connection.transaction()?;
        records::remove(&transaction, &stopped.id)?;
        if let Some(coordinate) = stopped.coordinate() {
            transaction
                .prepare_cached(
                    "UPDATE coordinates SET latest_id = NULL, latest_at = NULL
                 WHERE kind = ?1 AND pubkey = ?2 AND identifier = ?3 AND latest_id = ?4",
                )?
                .execute(params![
                    coordinate.kind,
                    coordinate.public_key.as_bytes(),
                    coordinate.identifier,
                    stopped.id.as_bytes(),
                ])?;
        }
        for target in unmark {
            match target {
                DeletionTarget::Id { id, author } => {
                    transaction
                        .prepare_cached(
                            "DELETE FROM deleted_ids WHERE event_id = ?1 AND author = ?2",
                        )?
                        .execute(params![id.as_bytes(), author.as_bytes()])?;
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    transaction
                        .prepare_cached(
                            "UPDATE coordinates SET deleted_before = NULL
                         WHERE kind = ?1 AND pubkey = ?2 AND identifier = ?3
                           AND deleted_before = ?4",
                        )?
                        .execute(params![
                            coordinate.kind,
                            coordinate.public_key.as_bytes(),
                            coordinate.identifier,
                            values::timestamp(*before)
                        ])?;
                }
            }
        }
        transaction.commit()?;
        let mut deleted = self
            .deleted
            .write()
            .expect("SQLite deletion index lock poisoned");
        for target in unmark {
            if let DeletionTarget::Id { id, author } = target {
                deleted.remove(&(*id, *author));
            }
        }
        Ok(())
    }

    fn read(&self, filters: &[FilterSnapshot]) -> Result<Vec<EventWithRelays>, Self::Error> {
        let mut connection = self
            .reader
            .lock()
            .expect("SQLite event store lock poisoned");
        let transaction = connection.transaction()?;
        let records = records::read(&transaction, filters)?;
        transaction.commit()?;
        Ok(records)
    }

    fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
        coordinate_state(
            &self
                .reader
                .lock()
                .expect("SQLite event store lock poisoned"),
            coordinate,
        )
    }

    fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
        Ok(self
            .deleted
            .read()
            .expect("SQLite deletion index lock poisoned")
            .contains(&(*id, *author)))
    }

    /// `COUNT(*)` over `events` on the reader connection: SQLite keeps no row count, so it walks
    /// the smallest index, linear in stored events.
    fn count(&self) -> Result<u64, Self::Error> {
        let count: i64 = self
            .reader
            .lock()
            .expect("SQLite event store lock poisoned")
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        Ok(count as u64)
    }
}

#[cfg(feature = "uniffi")]
::uniffi::setup_scaffolding!();

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_builder::EventBuilder;
    use fava_event_store::{EventCache, EventStore};
    use fava_primitives::{
        KIND_EVENT_DELETION, KIND_METADATA, KIND_TEXT_NOTE, RelayUrl, Tag, Timestamp,
    };
    use fava_test_support::TestAccount;

    async fn record(account: &TestAccount, at: u64) -> EventWithRelays {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_METADATA)
                    .set_content("profile")
                    .created_at(Timestamp::from_secs(at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
        EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        }
    }

    async fn deletion(account: &TestAccount, at: u64, tags: Vec<Tag>) -> EventWithRelays {
        let event = account
            .sign(
                EventBuilder::new()
                    .kind(KIND_EVENT_DELETION)
                    .add_tags(tags)
                    .created_at(Timestamp::from_secs(at))
                    .finalize(account.public_key())
                    .unwrap(),
            )
            .await;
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

    #[tokio::test]
    async fn count_is_the_stored_events_without_coordinates_or_markers() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        assert_eq!(backend.count().unwrap(), 0);
        let old = record(&author, 1).await;
        let new = record(&author, 2).await;
        backend.write(&[change(&old)]).unwrap();
        backend.write(&[change(&new)]).unwrap();
        // Both versions of the replaceable event count; the coordinate row does not.
        assert_eq!(backend.count().unwrap(), 2);
        backend
            .write(&[EventChange {
                event: Some(deletion(&author, 3, vec![Tag::event(old.id())]).await),
                deletes: vec![old.id()],
                mark_deleted: vec![DeletionTarget::Id {
                    id: old.id(),
                    author: author.public_key(),
                }],
                ..Default::default()
            }])
            .unwrap();
        // The deletion event is an event; its marker and the removed event are not counted.
        assert_eq!(backend.count().unwrap(), 2);
    }

    #[tokio::test]
    async fn event_removal_preserves_targeted_rank_and_author_qualified_deletion() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let new = record(&author, 2).await;
        let coordinate = new.event.coordinate().unwrap();
        backend.write(&[change(&new)]).unwrap();
        backend
            .write(&[EventChange {
                event: Some(deletion(&author, 3, vec![Tag::event(new.id())]).await),
                deletes: vec![new.id()],
                mark_deleted: vec![DeletionTarget::Id {
                    id: new.id(),
                    author: author.public_key(),
                }],
                ..Default::default()
            }])
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        assert!(backend.is_deleted(&new.id(), &author.public_key()).unwrap());
        assert!(
            !backend
                .is_deleted(&new.id(), &TestAccount::new("other").public_key())
                .unwrap()
        );
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(new.id())])
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn signature_and_relay_updates_are_additive() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = record(&TestAccount::new("author"), 1).await;
        let mut event = (*signed.event).clone();
        event.sig = None;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventWithRelays {
            event: Arc::new(event),
            relays: [relay.clone()].into(),
        };
        backend.write(&[change(&unsigned)]).unwrap();
        let signed = EventWithRelays {
            event: Arc::clone(&signed.event),
            relays: [relay].into(),
        };
        backend.write(&[change(&signed)]).unwrap();
        backend.write(&[change(&unsigned)]).unwrap();
        assert_eq!(
            backend.read(&[FilterSnapshot::new()]).unwrap(),
            vec![signed]
        );
    }

    #[tokio::test]
    async fn duplicate_arrivals_only_write_new_signature_and_association_information() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        // An ordinary kind: a replaceable one also writes its coordinate pointer every time.
        let author = TestAccount::new("author");
        let signed = EventWithRelays {
            event: Arc::new(
                author
                    .sign(
                        EventBuilder::new()
                            .kind(KIND_TEXT_NOTE)
                            .set_content("gm")
                            .finalize(author.public_key())
                            .unwrap(),
                    )
                    .await,
            ),
            relays: Default::default(),
        };
        let mut event = (*signed.event).clone();
        event.sig = None;
        let unsigned = EventWithRelays {
            event: Arc::new(event),
            relays: Default::default(),
        };
        let write = |record: EventWithRelays| backend.write(&[change(&record)]).unwrap();
        let changed = || backend.connection.lock().unwrap().total_changes();
        write(unsigned.clone());
        let inserted = changed();
        write(unsigned);
        assert_eq!(changed(), inserted);
        write(signed.clone());
        assert_eq!(changed(), inserted + 1);
        write(signed.clone());
        assert_eq!(changed(), inserted + 1);

        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let associate = || {
            write(EventWithRelays {
                event: Arc::clone(&signed.event),
                relays: [relay.clone()].into(),
            })
        };
        associate();
        assert_eq!(changed(), inserted + 2);
        associate();
        assert_eq!(changed(), inserted + 2);
        let selected = backend
            .read(&[FilterSnapshot::new().id(signed.id())])
            .unwrap();
        assert_eq!(selected[0].event, signed.event);
        assert_eq!(selected[0].relays, [relay].into());
    }

    #[tokio::test]
    async fn transaction_rollback_commit_removal_and_reopen_preserve_separate_state() {
        let path = std::env::temp_dir().join(format!(
            "fava-sqlite-transaction-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let author = TestAccount::new("author");
        let target = record(&author, 1).await;
        let coordinate = target.event.coordinate().unwrap();
        let mut deleter = deletion(
            &author,
            10,
            vec![
                Tag::event(target.id()),
                Tag::coordinate(&coordinate, None),
                Tag::identifier("retained tag"),
            ],
        )
        .await;
        deleter.relays = [RelayUrl::parse("wss://relay.example").unwrap()].into();
        let event = deleter;
        let update = EventChange {
            mark_deleted: vec![
                DeletionTarget::Id {
                    id: target.id(),
                    author: author.public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate: coordinate.clone(),
                    before: Timestamp::from_secs(10),
                },
            ],
            ..change(&event)
        };
        let backend = SqliteStoreBackend::open(&path).unwrap();
        backend
            .connection
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER fail_marker AFTER INSERT ON deleted_ids
             BEGIN SELECT RAISE(ABORT, 'transaction fixture'); END;",
            )
            .unwrap();
        // The second change fails after the first inserted a row and updated its coordinate.
        // Neither one may survive the failure, whether read on disk or through the cache.
        let batch = [change(&target), update.clone()];
        let filters = [FilterSnapshot::new().ids([target.id(), event.id()])];
        assert!(backend.write(&batch).is_err());
        let cache = EventStore::new(backend.clone());
        cache.write(&batch);
        cache.flush();
        assert!(cache.query(&filters, None).unwrap().is_empty());
        drop(cache);
        assert!(backend.read(&filters).unwrap().is_empty());
        assert_eq!(
            backend.latest(&coordinate).unwrap(),
            CoordinateState::default()
        );
        assert!(
            !backend
                .is_deleted(&target.id(), &author.public_key())
                .unwrap()
        );
        for table in ["event_tags", "event_relays"] {
            assert_eq!(
                backend
                    .connection
                    .lock()
                    .unwrap()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        backend
            .connection
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_marker")
            .unwrap();
        backend.write(std::slice::from_ref(&update)).unwrap();
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert_eq!(
            reopened
                .read(&[FilterSnapshot::new().id(event.id())])
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&event)
        );
        assert!(
            reopened
                .is_deleted(&target.id(), &author.public_key())
                .unwrap()
        );
        drop(reopened);
        backend
            .write(&[EventChange {
                deletes: vec![event.id()],
                ..Default::default()
            }])
            .unwrap();
        for table in ["events", "event_tags", "event_relays"] {
            assert_eq!(
                backend
                    .connection
                    .lock()
                    .unwrap()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        drop(backend);
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert!(
            reopened
                .read(&[FilterSnapshot::new().id(event.id())])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            reopened.latest(&coordinate).unwrap(),
            CoordinateState {
                latest: None,
                deleted_before: Some(Timestamp::from_secs(10))
            }
        );
        assert!(
            reopened
                .is_deleted(&target.id(), &author.public_key())
                .unwrap()
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn ordinary_deletion_check_does_not_acquire_the_database_connection() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let event = record(&TestAccount::new("author"), 1).await;
        let _connection = backend.connection.lock().unwrap();
        assert!(
            !backend
                .is_deleted(&event.id(), &event.event.pubkey)
                .unwrap()
        );
    }

    #[tokio::test]
    async fn file_reads_run_on_their_own_connection_and_see_committed_writes() {
        let path = std::env::temp_dir().join(format!(
            "fava-reader-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let backend = SqliteStoreBackend::open(&path).unwrap();
        let record = record(&TestAccount::new("author"), 1).await;
        backend.write(&[change(&record)]).unwrap();
        let _writer = backend.connection.lock().unwrap();
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().id(record.id())])
                .unwrap()
                .len(),
            1
        );
        assert!(
            backend
                .latest(&record.event.coordinate().unwrap())
                .unwrap()
                .latest
                .is_some()
        );
        drop(_writer);
        drop(backend);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[tokio::test]
    async fn memory_database_shares_the_writer_connection() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        assert!(Arc::ptr_eq(&backend.connection, &backend.reader));
    }

    #[tokio::test]
    async fn reopening_restores_rank_cutoff_and_exact_deletion_index_without_events() {
        let path = std::env::temp_dir().join(format!(
            "fava-targeted-metadata-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let author = TestAccount::new("author");
        let record = record(&author, 1).await;
        let coordinate = record.event.coordinate().unwrap();
        let cutoff = Timestamp::from_secs(2);
        let delete = deletion(
            &author,
            2,
            vec![Tag::event(record.id()), Tag::coordinate(&coordinate, None)],
        )
        .await;
        let markers = vec![
            DeletionTarget::Id {
                id: record.id(),
                author: author.public_key(),
            },
            DeletionTarget::Coordinate {
                coordinate: coordinate.clone(),
                before: cutoff,
            },
        ];
        {
            let backend = SqliteStoreBackend::open(&path).unwrap();
            backend.write(&[change(&record)]).unwrap();
            backend.write(&[change(&delete)]).unwrap();
            assert!(
                !backend
                    .is_deleted(&record.id(), &author.public_key())
                    .unwrap()
            );
            assert_eq!(backend.latest(&coordinate).unwrap().deleted_before, None);
            backend
                .write(&[EventChange {
                    deletes: vec![record.id()],
                    mark_deleted: markers.clone(),
                    ..Default::default()
                }])
                .unwrap();
        }
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert!(
            reopened
                .read(&[FilterSnapshot::new().id(record.id())])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            reopened.latest(&coordinate).unwrap(),
            CoordinateState {
                latest: Some(EventRank::of(&record.event)),
                deleted_before: Some(cutoff),
            }
        );
        let connection = reopened.connection.lock().unwrap();
        assert!(
            reopened
                .is_deleted(&record.id(), &author.public_key())
                .unwrap()
        );
        drop(connection);
        let mismatched = DeletionTarget::Coordinate {
            coordinate: coordinate.clone(),
            before: Timestamp::from_secs(1),
        };
        reopened.stop(&delete.event, &[mismatched]).unwrap();
        assert!(
            reopened
                .is_deleted(&record.id(), &author.public_key())
                .unwrap()
        );
        assert_eq!(
            reopened.latest(&coordinate).unwrap().deleted_before,
            Some(cutoff)
        );
        reopened.stop(&delete.event, &markers).unwrap();
        assert!(
            !reopened
                .is_deleted(&record.id(), &author.public_key())
                .unwrap()
        );
        assert_eq!(reopened.latest(&coordinate).unwrap().deleted_before, None);
        drop(reopened);
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert!(
            !reopened
                .is_deleted(&record.id(), &author.public_key())
                .unwrap()
        );
        assert_eq!(reopened.latest(&coordinate).unwrap().deleted_before, None);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn replacing_an_event_hard_deletes_the_replaced_row_and_its_auxiliary_rows() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let old = EventWithRelays {
            event: Arc::new(
                author
                    .sign(
                        EventBuilder::new()
                            .kind(KIND_METADATA)
                            .set_content("v1")
                            .add_tags([Tag::hashtag("old")])
                            .created_at(Timestamp::from_secs(1))
                            .finalize(author.public_key())
                            .unwrap(),
                    )
                    .await,
            ),
            relays: [relay.clone()].into(),
        };
        let new = EventWithRelays {
            event: Arc::new(
                author
                    .sign(
                        EventBuilder::new()
                            .kind(KIND_METADATA)
                            .set_content("v2")
                            .add_tags([Tag::hashtag("new")])
                            .created_at(Timestamp::from_secs(2))
                            .finalize(author.public_key())
                            .unwrap(),
                    )
                    .await,
            ),
            relays: [relay].into(),
        };
        let coordinate = old.event.coordinate().unwrap();
        backend.write(&[change(&old)]).unwrap();
        backend
            .write(&[EventChange {
                event: Some(new.clone()),
                replaces: vec![old.id()],
                ..Default::default()
            }])
            .unwrap();
        assert_eq!(backend.count().unwrap(), 1);
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(old.id())])
                .unwrap()
                .is_empty()
        );
        assert!(
            backend
                .read(&[FilterSnapshot::new().hashtag("old")])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            backend.read(&[FilterSnapshot::new().id(new.id())]).unwrap(),
            vec![new.clone()]
        );
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(&new.event))
        );
        for table in ["events", "event_tags", "event_relays"] {
            assert_eq!(
                backend
                    .connection
                    .lock()
                    .unwrap()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .unwrap(),
                1,
                "{table} should hold only the replacement"
            );
        }
    }

    #[tokio::test]
    async fn limited_read_breaks_equal_timestamp_ties_by_ascending_id_regardless_of_insert_order() {
        let author = TestAccount::new("tie-author");
        let first = EventWithRelays {
            event: Arc::new(author.note("alpha", 100).await),
            relays: Default::default(),
        };
        let second = EventWithRelays {
            event: Arc::new(author.note("beta", 100).await),
            relays: Default::default(),
        };
        assert_eq!(first.event.created_at, second.event.created_at);
        let (smaller, larger) = if first.id() < second.id() {
            (first, second)
        } else {
            (second, first)
        };

        for order in [[smaller.clone(), larger.clone()], [larger, smaller.clone()]] {
            let backend = SqliteStoreBackend::open(":memory:").unwrap();
            for item in order {
                backend.write(&[change(&item)]).unwrap();
            }
            let found = backend
                .read(&[FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(1)])
                .unwrap();
            assert_eq!(found, vec![smaller.clone()]);
        }
    }

    #[test]
    fn limited_time_kind_and_author_kind_queries_use_index_order_without_temp_btree() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let connection = backend.connection.lock().unwrap();
        let pubkey = vec![1u8; 32];
        let now = values::timestamp(Timestamp::now()).to_vec();

        let queries: [(&str, Vec<rusqlite::types::Value>); 3] = [
            (
                "EXPLAIN QUERY PLAN SELECT seq, id, pubkey, created_at, kind, content, sig, tags \
                 FROM events WHERE (expires_at IS NULL OR expires_at >= ?1) \
                 ORDER BY created_at DESC, id ASC LIMIT ?2",
                vec![now.clone().into(), 10i64.into()],
            ),
            (
                "EXPLAIN QUERY PLAN SELECT seq, id, pubkey, created_at, kind, content, sig, tags \
                 FROM events WHERE kind = ?1 AND (expires_at IS NULL OR expires_at >= ?2) \
                 ORDER BY created_at DESC, id ASC LIMIT ?3",
                vec![1i64.into(), now.clone().into(), 10i64.into()],
            ),
            (
                "EXPLAIN QUERY PLAN SELECT seq, id, pubkey, created_at, kind, content, sig, tags \
                 FROM events WHERE pubkey = ?1 AND kind = ?2 AND (expires_at IS NULL OR expires_at >= ?3) \
                 ORDER BY created_at DESC, id ASC LIMIT ?4",
                vec![pubkey.into(), 1i64.into(), now.into(), 10i64.into()],
            ),
        ];

        for (sql, params) in queries {
            let mut stmt = connection.prepare(sql).unwrap();
            let details: Vec<String> = stmt
                .query_map(rusqlite::params_from_iter(params.iter()), |row| {
                    row.get::<_, String>(3)
                })
                .unwrap()
                .map(|row| row.unwrap())
                .collect();
            assert!(
                details.iter().all(|line| !line.contains("TEMP B-TREE")),
                "query should use index order without TEMP B-TREE: {details:?}"
            );
        }
    }

    #[test]
    fn opening_existing_database_upgrades_legacy_time_indexes() {
        let dir = std::env::temp_dir().join(format!(
            "fava-sqlite-index-upgrade-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("events.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE events (
                    seq INTEGER PRIMARY KEY,
                    id BLOB NOT NULL UNIQUE,
                    pubkey BLOB NOT NULL,
                    created_at BLOB NOT NULL,
                    kind INTEGER NOT NULL,
                    content TEXT NOT NULL,
                    sig BLOB,
                    tags TEXT NOT NULL,
                    expires_at BLOB
                );
                CREATE INDEX events_author_kind_time ON events(pubkey, kind, created_at);
                CREATE INDEX events_kind_time ON events(kind, created_at);
                CREATE INDEX events_time ON events(created_at);",
            )
            .unwrap();
        }

        let backend = SqliteStoreBackend::open(&path).unwrap();
        let connection = backend.connection.lock().unwrap();
        let now = values::timestamp(Timestamp::now()).to_vec();
        let mut stmt = connection
            .prepare(
                "EXPLAIN QUERY PLAN SELECT seq, id, pubkey, created_at, kind, content, sig, tags \
                 FROM events WHERE kind = ?1 AND (expires_at IS NULL OR expires_at >= ?2) \
                 ORDER BY created_at DESC, id ASC LIMIT ?3",
            )
            .unwrap();
        let details: Vec<String> = stmt
            .query_map(params![1i64, now, 10i64], |row| row.get::<_, String>(3))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert!(
            details.iter().all(|line| !line.contains("TEMP B-TREE")),
            "upgraded DB should use index order without TEMP B-TREE: {details:?}"
        );
        drop(stmt);
        drop(connection);
        drop(backend);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
