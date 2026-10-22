//! SQLite additive records and targeted coordinate/deletion metadata.
#![doc = include_str!("../README.md")]

use fava_event_model::{
    CoordinateState, DeletionTarget, EventRecord, matches_filter, merge_record,
};
use fava_event_store::{CacheWrite, StoreBackend};
use nostr::prelude::{Coordinate, EventId, Filter, PublicKey};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS records (id BLOB PRIMARY KEY, record TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS coordinates (coordinate TEXT PRIMARY KEY, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS deleted_ids (target TEXT PRIMARY KEY);
"#;

#[derive(Debug)]
pub enum SqliteStoreError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
}
impl fmt::Display for SqliteStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => error.fmt(f),
            Self::Json(error) => error.fmt(f),
        }
    }
}
impl std::error::Error for SqliteStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(error) => Some(error),
            Self::Json(error) => Some(error),
        }
    }
}
impl From<rusqlite::Error> for SqliteStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}
impl From<serde_json::Error> for SqliteStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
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
            let mut query = connection.prepare("SELECT target FROM deleted_ids")?;
            for row in query.query_map([], |row| row.get::<_, String>(0))? {
                deleted.insert(serde_json::from_str(&row?)?);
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
    let value: Option<String> = connection
        .query_row(
            "SELECT state FROM coordinates WHERE coordinate = ?1",
            [serde_json::to_string(coordinate)?],
            |row| row.get(0),
        )
        .optional()?;
    Ok(match value {
        Some(value) => serde_json::from_str(&value)?,
        None => CoordinateState::default(),
    })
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
            let existing: Option<String> = transaction
                .query_row(
                    "SELECT record FROM records WHERE id = ?1",
                    [record.id().as_bytes().as_slice()],
                    |row| row.get(0),
                )
                .optional()?;
            let mut incoming = record.clone();
            if let Some(existing) = existing {
                merge_record(&mut incoming, &serde_json::from_str(&existing)?);
            }
            transaction.execute("INSERT INTO records (id, record) VALUES (?1, ?2) ON CONFLICT(id) DO UPDATE SET record = excluded.record", params![record.id().as_bytes().as_slice(), serde_json::to_string(&incoming)?])?;
        }
        let mut coordinates = std::collections::BTreeMap::new();
        for (coordinate, rank) in &update.latest {
            let mut state = coordinate_state(&transaction, coordinate)?;
            state.latest = Some(*rank);
            coordinates.insert(coordinate.clone(), state);
        }
        for deletion in &update.deletions {
            match deletion {
                DeletionTarget::Id { id, author } => {
                    transaction.execute(
                        "INSERT OR IGNORE INTO deleted_ids (target) VALUES (?1)",
                        [serde_json::to_string(&(*id, *author))?],
                    )?;
                }
                DeletionTarget::Coordinate { coordinate, before } => {
                    if !coordinates.contains_key(coordinate) {
                        coordinates.insert(
                            coordinate.clone(),
                            coordinate_state(&transaction, coordinate)?,
                        );
                    }
                    let state = coordinates.get_mut(coordinate).unwrap();
                    state.deleted_before =
                        Some(state.deleted_before.map_or(*before, |old| old.max(*before)));
                }
            }
        }
        for (coordinate, state) in coordinates {
            transaction.execute("INSERT INTO coordinates (coordinate, state) VALUES (?1, ?2) ON CONFLICT(coordinate) DO UPDATE SET state = excluded.state", params![serde_json::to_string(&coordinate)?, serde_json::to_string(&state)?])?;
        }
        for id in &update.removed {
            transaction.execute(
                "DELETE FROM records WHERE id = ?1",
                [id.as_bytes().as_slice()],
            )?;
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
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        let connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        let mut encoded = Vec::new();
        if filters
            .iter()
            .all(|filter| filter.ids.as_ref().is_some_and(|ids| !ids.is_empty()))
        {
            let ids: BTreeSet<_> = filters
                .iter()
                .flat_map(|filter| filter.ids.iter().flatten().copied())
                .collect();
            let mut query =
                connection.prepare_cached("SELECT record FROM records WHERE id = ?1")?;
            for id in ids {
                if let Some(record) = query
                    .query_row([id.as_bytes().as_slice()], |row| row.get::<_, String>(0))
                    .optional()?
                {
                    encoded.push(record);
                }
            }
        } else {
            let mut query = connection.prepare("SELECT record FROM records")?;
            for row in query.query_map([], |row| row.get::<_, String>(0))? {
                encoded.push(row?);
            }
        }
        let mut records = Vec::new();
        for encoded in encoded {
            let record: EventRecord = serde_json::from_str(&encoded)?;
            if filters
                .iter()
                .any(|filter| matches_filter(record.event(), filter))
            {
                records.push(record);
            }
        }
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

    fn count(&self) -> Result<u64, Self::Error> {
        let connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        Ok(
            connection.query_row("SELECT COUNT(*) FROM records", [], |row| {
                row.get::<_, i64>(0)
            })? as u64,
        )
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        let connection = self
            .connection
            .lock()
            .expect("SQLite event store lock poisoned");
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE id = ?1)",
            [id.as_bytes().as_slice()],
            |row| row.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::{Event, EventRank};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Timestamp};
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
                latest: [(coordinate.clone(), EventRank::of(new.event()))].into(),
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
                    latest: [(coordinate.clone(), EventRank::of(record.event()))].into(),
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
        assert_eq!(reopened.count().unwrap(), 0);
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
