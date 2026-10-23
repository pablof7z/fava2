//! SQLite additive records and targeted coordinate/deletion metadata.
#![doc = include_str!("../README.md")]

mod records;
mod values;

use fava_event_model::{CoordinateState, DeletionTarget, EventRank, EventRecord};
use fava_event_store::{CacheWrite, StoreBackend};
use nostr::prelude::{Coordinate, EventId, Filter, PublicKey};
use rusqlite::{Connection, OptionalExtension, params};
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
    tags TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_author_kind_time ON events(pubkey, kind, created_at);
CREATE INDEX IF NOT EXISTS events_kind_time ON events(kind, created_at);
CREATE INDEX IF NOT EXISTS events_time ON events(created_at);
CREATE TABLE IF NOT EXISTS event_tags (
    name TEXT NOT NULL,
    value TEXT NOT NULL,
    event_seq INTEGER NOT NULL,
    PRIMARY KEY(name, value, event_seq)
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS event_relays (
    event_seq INTEGER NOT NULL REFERENCES events(seq) ON DELETE CASCADE,
    relay TEXT NOT NULL,
    observed_at BLOB,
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
    connection: Arc<Mutex<Connection>>,
    // Exact compact marker keys, loaded once. Ordinary arrivals never read deletion events.
    deleted: Arc<RwLock<HashSet<(EventId, PublicKey)>>>,
}

impl SqliteStoreBackend {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteStoreError> {
        let connection = Connection::open(path)?;
        connection.execute_batch(SCHEMA)?;
        let mut deleted = HashSet::new();
        {
            let mut query = connection.prepare("SELECT event_id, author FROM deleted_ids")?;
            for row in query.query_map([], |row| {
                Ok((
                    values::blob(row, 0, |bytes| Ok(EventId::from_slice(bytes)?))?,
                    values::blob(row, 1, |bytes| Ok(PublicKey::from_slice(bytes)?))?,
                ))
            })? {
                deleted.insert(row?);
            }
        }
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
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
                coordinate.kind.as_u16(),
                coordinate.public_key.as_bytes(),
                coordinate.identifier
            ],
            |row| {
                let latest = if matches!(row.get_ref(0)?, rusqlite::types::ValueRef::Null) {
                    None
                } else {
                    Some(EventRank {
                        id: values::blob(row, 0, |bytes| Ok(EventId::from_slice(bytes)?))?,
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

    fn write(&self, update: &CacheWrite) -> Result<(), Self::Error> {
        let mut connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        let transaction = connection.transaction()?;
        for record in &update.records {
            records::write(&transaction, record)?;
        }
        for (coordinate, rank) in &update.latest {
            transaction
                .prepare_cached(
                    "INSERT INTO coordinates (kind, pubkey, identifier, latest_id, latest_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(kind, pubkey, identifier) DO UPDATE SET
                 latest_id = excluded.latest_id, latest_at = excluded.latest_at",
                )?
                .execute(params![
                    coordinate.kind.as_u16(),
                    coordinate.public_key.as_bytes(),
                    coordinate.identifier,
                    rank.map(|rank| rank.id.to_bytes()),
                    rank.map(|rank| values::timestamp(rank.created_at))
                ])?;
        }
        for deletion in &update.deletions {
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
                            coordinate.kind.as_u16(),
                            coordinate.public_key.as_bytes(),
                            coordinate.identifier,
                            values::timestamp(*before)
                        ])?;
                }
            }
        }
        for unmark in &update.unmarks {
            match unmark {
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
                            coordinate.kind.as_u16(),
                            coordinate.public_key.as_bytes(),
                            coordinate.identifier,
                            values::timestamp(*before)
                        ])?;
                }
            }
        }
        for id in &update.removed {
            records::remove(&transaction, id)?;
        }
        transaction.commit()?;
        let mut deleted = self
            .deleted
            .write()
            .expect("SQLite deletion index lock poisoned");
        for target in &update.deletions {
            if let DeletionTarget::Id { id, author } = target {
                deleted.insert((*id, *author));
            }
        }
        for target in &update.unmarks {
            if let DeletionTarget::Id { id, author } = target {
                deleted.remove(&(*id, *author));
            }
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        let mut connection = self
            .connection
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
                .connection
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

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        let connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM events WHERE id = ?1)",
            [id.as_bytes().as_slice()],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::{Event, EventRank};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Tag, Timestamp};
    fn record(keys: &Keys, at: u64) -> EventRecord {
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    }

    #[test]
    fn event_removal_preserves_targeted_rank_and_author_qualified_deletion() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, 1);
        let new = record(&keys, 2);
        let coordinate = new.event().coordinate().unwrap();
        backend
            .write(&CacheWrite {
                records: vec![new.clone()],
                latest: [(coordinate.clone(), Some(EventRank::of(new.event())))].into(),
                ..Default::default()
            })
            .unwrap();
        backend
            .write(&CacheWrite {
                records: vec![old],
                removed: [new.id()].into(),
                deletions: vec![DeletionTarget::Id {
                    id: new.id(),
                    author: keys.public_key(),
                }],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            backend.latest(&coordinate).unwrap().latest,
            Some(EventRank::of(new.event()))
        );
        assert!(backend.is_deleted(&new.id(), &keys.public_key()).unwrap());
        assert!(
            !backend
                .is_deleted(&new.id(), &Keys::generate().public_key())
                .unwrap()
        );
        assert!(!backend.contains(&new.id()).unwrap());
    }

    #[test]
    fn signature_and_relay_updates_are_additive() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = record(&Keys::generate(), 1);
        let mut event = (**signed.event()).clone();
        event.sig = None;
        let relay = nostr::prelude::RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventRecord::new(Arc::new(event), [(relay.clone(), None)].into());
        backend
            .write(&CacheWrite {
                records: vec![unsigned.clone()],
                ..Default::default()
            })
            .unwrap();
        let signed = EventRecord::new(
            Arc::clone(signed.event()),
            [(relay, Some(Timestamp::from_secs(2)))].into(),
        );
        backend
            .write(&CacheWrite {
                records: vec![signed.clone()],
                ..Default::default()
            })
            .unwrap();
        backend
            .write(&CacheWrite {
                records: vec![unsigned],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(backend.read(&[Filter::new()]).unwrap(), vec![signed]);
    }

    #[test]
    fn duplicate_arrivals_only_write_new_signature_and_association_information() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = record(&Keys::generate(), 1);
        let mut event = (**signed.event()).clone();
        event.sig = None;
        let unsigned = EventRecord::new(Arc::new(event), Default::default());
        let write = |record| {
            backend
                .write(&CacheWrite {
                    records: vec![record],
                    ..Default::default()
                })
                .unwrap()
        };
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
        let associate = |at| {
            write(EventRecord::new(
                Arc::clone(signed.event()),
                [(relay.clone(), at)].into(),
            ))
        };
        associate(None);
        assert_eq!(changed(), inserted + 2);
        associate(Some(Timestamp::from_secs(10)));
        assert_eq!(changed(), inserted + 3);
        associate(Some(Timestamp::from_secs(20)));
        assert_eq!(changed(), inserted + 4);
        associate(Some(Timestamp::from_secs(15)));
        associate(None);
        assert_eq!(changed(), inserted + 4);
        let selected = backend.read(&[Filter::new().id(signed.id())]).unwrap();
        assert_eq!(selected[0].event(), signed.event());
        assert_eq!(
            selected[0].relays(),
            &[(relay, Some(Timestamp::from_secs(20)))].into()
        );
    }

    #[test]
    fn transaction_rollback_commit_removal_and_reopen_preserve_separate_state() {
        let path = std::env::temp_dir().join(format!(
            "fava-sqlite-transaction-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let keys = Keys::generate();
        let event: Event = EventBuilder::new(Kind::Metadata, "profile")
            .custom_created_at(Timestamp::from_secs(1))
            .tag(Tag::identifier("retained tag"))
            .finalize(&keys)
            .unwrap()
            .into();
        let event = EventRecord::new(
            Arc::new(event),
            [(
                RelayUrl::parse("wss://relay.example").unwrap(),
                Some(Timestamp::from_secs(4)),
            )]
            .into(),
        );
        let coordinate = event.event().coordinate().unwrap();
        let update = CacheWrite {
            records: vec![event.clone()],
            latest: [(coordinate.clone(), Some(EventRank::of(event.event())))].into(),
            deletions: vec![
                DeletionTarget::Id {
                    id: event.id(),
                    author: keys.public_key(),
                },
                DeletionTarget::Coordinate {
                    coordinate: coordinate.clone(),
                    before: Timestamp::from_secs(10),
                },
            ],
            ..Default::default()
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
        assert!(backend.write(&update).is_err());
        assert!(!backend.contains(&event.id()).unwrap());
        assert_eq!(
            backend.latest(&coordinate).unwrap(),
            CoordinateState::default()
        );
        assert!(!backend.is_deleted(&event.id(), &keys.public_key()).unwrap());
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
        backend.write(&update).unwrap();
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert_eq!(
            reopened
                .read(&[Filter::new().id(event.id())])
                .unwrap()
                .as_slice(),
            std::slice::from_ref(&event)
        );
        assert!(
            reopened
                .is_deleted(&event.id(), &keys.public_key())
                .unwrap()
        );
        drop(reopened);
        backend
            .write(&CacheWrite {
                removed: [event.id()].into(),
                deletions: vec![DeletionTarget::Coordinate {
                    coordinate: coordinate.clone(),
                    before: Timestamp::from_secs(5),
                }],
                ..Default::default()
            })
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
        assert!(!reopened.contains(&event.id()).unwrap());
        assert_eq!(
            reopened.latest(&coordinate).unwrap(),
            CoordinateState {
                latest: Some(EventRank::of(event.event())),
                deleted_before: Some(Timestamp::from_secs(10))
            }
        );
        assert!(
            reopened
                .is_deleted(&event.id(), &keys.public_key())
                .unwrap()
        );
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn ordinary_deletion_check_does_not_acquire_the_database_connection() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let event = record(&Keys::generate(), 1);
        let _connection = backend.connection.lock().unwrap();
        assert!(
            !backend
                .is_deleted(&event.id(), &event.event().pubkey)
                .unwrap()
        );
    }

    #[test]
    fn reopening_restores_rank_cutoff_and_exact_deletion_index_without_events() {
        let path = std::env::temp_dir().join(format!(
            "fava-targeted-metadata-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let keys = Keys::generate();
        let record = record(&keys, 1);
        let coordinate = record.event().coordinate().unwrap();
        let cutoff = Timestamp::from_secs(2);
        {
            let backend = SqliteStoreBackend::open(&path).unwrap();
            backend
                .write(&CacheWrite {
                    latest: [(coordinate.clone(), Some(EventRank::of(record.event())))].into(),
                    deletions: vec![
                        DeletionTarget::Id {
                            id: record.id(),
                            author: keys.public_key(),
                        },
                        DeletionTarget::Coordinate {
                            coordinate: coordinate.clone(),
                            before: cutoff,
                        },
                    ],
                    ..Default::default()
                })
                .unwrap();
        }
        let reopened = SqliteStoreBackend::open(&path).unwrap();
        assert!(!reopened.contains(&record.id()).unwrap());
        assert_eq!(
            reopened.latest(&coordinate).unwrap(),
            CoordinateState {
                latest: Some(EventRank::of(record.event())),
                deleted_before: Some(cutoff),
            }
        );
        let connection = reopened.connection.lock().unwrap();
        assert!(
            reopened
                .is_deleted(&record.id(), &keys.public_key())
                .unwrap()
        );
        drop(connection);
        drop(reopened);
        std::fs::remove_file(path).unwrap();
    }
}
