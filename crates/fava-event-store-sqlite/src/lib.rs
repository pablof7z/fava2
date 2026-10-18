//! SQLite physical storage for event records and their facts.
#![doc = include_str!("../README.md")]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use fava_event_model::{EventFacts, EventLookup, EventRecord, matches_filter, merge_record};
use fava_event_store::StoreBackend;
use nostr::prelude::{EventId, Filter};
use rusqlite::{Connection, OptionalExtension, params};

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS records (id BLOB PRIMARY KEY, record TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS deletion_facts (id BLOB PRIMARY KEY, event TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS coordinate_facts (coordinate TEXT PRIMARY KEY, event TEXT NOT NULL);
"#;

/// SQLite's physical-operation failures.
#[derive(Debug)]
pub enum SqliteStoreError {
    Sqlite(rusqlite::Error),
    Json(serde_json::Error),
}

impl fmt::Display for SqliteStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => error.fmt(formatter),
            Self::Json(error) => error.fmt(formatter),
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

/// One SQLite database holding physical records and their selection facts.
#[derive(Clone)]
pub struct SqliteStoreBackend {
    connection: Arc<Mutex<Connection>>,
    transient: Arc<Mutex<BTreeMap<EventId, EventRecord>>>,
}

impl SqliteStoreBackend {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteStoreError> {
        let connection = Connection::open(path)?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
            transient: Arc::default(),
        })
    }

    fn connection(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .expect("SQLite event store lock poisoned")
    }
}

impl StoreBackend for SqliteStoreBackend {
    type Error = SqliteStoreError;

    fn write(&self, records: &[EventRecord], facts: &EventFacts) -> Result<(), Self::Error> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        for record in records {
            if record.event().kind.is_ephemeral() {
                let mut transient = self
                    .transient
                    .lock()
                    .expect("SQLite transient lock poisoned");
                transient
                    .entry(record.id())
                    .and_modify(|held| merge_record(held, record))
                    .or_insert_with(|| record.clone());
                continue;
            }
            let existing = transaction
                .query_row(
                    "SELECT record FROM records WHERE id = ?1",
                    [record.id().as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let record = match existing {
                Some(existing) => {
                    let mut held = serde_json::from_str(&existing)?;
                    merge_record(&mut held, record);
                    held
                }
                None => record.clone(),
            };
            transaction.execute(
                "INSERT INTO records (id, record) VALUES (?1, ?2) \
                 ON CONFLICT(id) DO UPDATE SET record = excluded.record",
                params![
                    record.id().as_bytes().as_slice(),
                    serde_json::to_string(&record)?
                ],
            )?;
        }
        for event in &facts.deletions {
            transaction.execute(
                "INSERT INTO deletion_facts (id, event) VALUES (?1, ?2) \
                     ON CONFLICT(id) DO UPDATE SET event = excluded.event",
                params![
                    event.id.as_bytes().as_slice(),
                    serde_json::to_string(event)?
                ],
            )?;
        }
        for (coordinate, event) in &facts.latest_versions {
            transaction.execute(
                "INSERT INTO coordinate_facts (coordinate, event) VALUES (?1, ?2) \
                     ON CONFLICT(coordinate) DO UPDATE SET event = excluded.event",
                params![
                    serde_json::to_string(&coordinate)?,
                    serde_json::to_string(event)?
                ],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        let connection = self.connection();
        let mut statement = connection.prepare("SELECT record FROM records")?;
        let mut rows = statement.query([])?;
        let mut records = Vec::new();
        while let Some(row) = rows.next()? {
            let record: EventRecord = serde_json::from_str(&row.get::<_, String>(0)?)?;
            if filters
                .iter()
                .any(|filter| matches_filter(record.event(), filter))
            {
                records.push(record);
            }
        }
        records.extend(
            self.transient
                .lock()
                .expect("SQLite transient lock poisoned")
                .values()
                .filter(|record| {
                    filters
                        .iter()
                        .any(|filter| matches_filter(record.event(), filter))
                })
                .cloned(),
        );
        records.sort_by(|left, right| {
            right
                .event()
                .created_at
                .cmp(&left.event().created_at)
                .then_with(|| left.id().cmp(&right.id()))
        });
        Ok(records)
    }

    fn read_facts(&self, lookup: &EventLookup) -> Result<EventFacts, Self::Error> {
        let connection = self.connection();
        let mut facts = EventFacts::default();
        for id in &lookup.ids {
            if let Some(record) = self
                .transient
                .lock()
                .expect("SQLite transient lock poisoned")
                .get(id)
            {
                facts.events.insert(*id, Arc::clone(record.event()));
                facts.relays.insert(*id, record.relays().clone());
                continue;
            }
            let record = connection
                .query_row(
                    "SELECT record FROM records WHERE id = ?1",
                    [id.as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(record) = record {
                let record: EventRecord = serde_json::from_str(&record)?;
                facts.events.insert(*id, Arc::clone(record.event()));
                facts.relays.insert(*id, record.relays().clone());
            }
        }

        let mut deletions = connection.prepare("SELECT event FROM deletion_facts")?;
        let mut rows = deletions.query([])?;
        while let Some(row) = rows.next()? {
            facts
                .deletions
                .push(Arc::new(serde_json::from_str(&row.get::<_, String>(0)?)?));
        }

        for coordinate in &lookup.coordinates {
            let event = connection
                .query_row(
                    "SELECT event FROM coordinate_facts WHERE coordinate = ?1",
                    [serde_json::to_string(coordinate)?],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(event) = event {
                facts
                    .latest_versions
                    .insert(coordinate.clone(), Arc::new(serde_json::from_str(&event)?));
            }
        }
        Ok(facts)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        let connection = self.connection();
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM records", [], |row| row.get(0))?;
        Ok(count as u64
            + self
                .transient
                .lock()
                .expect("SQLite transient lock poisoned")
                .len() as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        if self
            .transient
            .lock()
            .expect("SQLite transient lock poisoned")
            .contains_key(id)
        {
            return Ok(true);
        }
        let connection = self.connection();
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE id = ?1)",
            [id.as_bytes().as_slice()],
            |row| row.get(0),
        )?)
    }

    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
        self.transient
            .lock()
            .expect("SQLite transient lock poisoned")
            .retain(|id, _| !ids.contains(id));
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        for id in ids {
            transaction.execute(
                "DELETE FROM records WHERE id = ?1",
                [id.as_bytes().as_slice()],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fava_event_model::Event;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

    fn record(keys: &Keys, kind: Kind, at: u64) -> EventRecord {
        let event: Event = EventBuilder::new(kind, "test")
            .custom_created_at(Timestamp::from_secs(at))
            .finalize(keys)
            .unwrap()
            .into();
        EventRecord::new(Arc::new(event), Default::default())
    }

    #[test]
    fn historical_body_does_not_change_supplied_coordinate_winner() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(&keys, Kind::Metadata, 1);
        let new = record(&keys, Kind::Metadata, 2);
        let coordinate = new.event().coordinate().unwrap();
        let mut facts = EventFacts::default();
        facts
            .latest_versions
            .insert(coordinate.clone(), Arc::clone(new.event()));
        backend.write(std::slice::from_ref(&new), &facts).unwrap();
        backend
            .write(std::slice::from_ref(&old), &EventFacts::default())
            .unwrap();
        assert!(backend.contains(&old.id()).unwrap());
        let found = backend
            .read_facts(&EventLookup {
                coordinates: BTreeSet::from([coordinate.clone()]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(found.latest_versions[&coordinate].id, new.id());
        backend.remove(&BTreeSet::from([new.id()])).unwrap();
        assert_eq!(
            backend
                .read_facts(&EventLookup {
                    coordinates: BTreeSet::from([coordinate.clone()]),
                    ..Default::default()
                })
                .unwrap()
                .latest_versions[&coordinate]
                .id,
            new.id()
        );
    }

    #[test]
    fn ephemeral_is_queryable_in_session_but_never_written_to_sqlite() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let record = record(&Keys::generate(), Kind::Custom(20001), 1);
        backend
            .write(std::slice::from_ref(&record), &EventFacts::default())
            .unwrap();
        assert_eq!(
            backend.read(&[Filter::new().id(record.id())]).unwrap(),
            vec![record.clone()]
        );
        assert!(backend.contains(&record.id()).unwrap());
        let disk_count: i64 = backend
            .connection()
            .query_row("SELECT COUNT(*) FROM records", [], |row| row.get(0))
            .unwrap();
        assert_eq!(disk_count, 0);
        let facts = backend
            .read_facts(&EventLookup {
                ids: BTreeSet::from([record.id()]),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(facts.events[&record.id()].id, record.id());
        backend.remove(&BTreeSet::from([record.id()])).unwrap();
        assert_eq!(backend.count().unwrap(), 0);
    }

    #[test]
    fn same_id_keeps_signature_and_monotonic_relay_facts() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = record(&Keys::generate(), Kind::TextNote, 1);
        let mut event = (**signed.event()).clone();
        event.sig = None;
        let relay = nostr::prelude::RelayUrl::parse("wss://relay.example").unwrap();
        let unsigned = EventRecord::new(Arc::new(event), BTreeMap::from([(relay.clone(), None)]));
        backend
            .write(std::slice::from_ref(&unsigned), &EventFacts::default())
            .unwrap();
        let confirmed = EventRecord::new(
            Arc::clone(signed.event()),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(3)))]),
        );
        backend
            .write(std::slice::from_ref(&confirmed), &EventFacts::default())
            .unwrap();
        backend.write(&[unsigned], &EventFacts::default()).unwrap();
        assert_eq!(backend.read(&[Filter::new()]).unwrap(), vec![confirmed]);
    }

    #[test]
    fn deleting_body_preserves_supplied_deletion_fact() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let target = record(&keys, Kind::TextNote, 1);
        let event: Event = EventBuilder::new(Kind::EventDeletion, "")
            .tags([Tag::event(target.id())])
            .custom_created_at(Timestamp::from_secs(2))
            .finalize(&keys)
            .unwrap()
            .into();
        let deletion = EventRecord::new(Arc::new(event), Default::default());
        let mut facts = EventFacts::default();
        facts.deletions.push(Arc::clone(deletion.event()));
        backend
            .write(&[target.clone(), deletion.clone()], &facts)
            .unwrap();
        backend
            .remove(&BTreeSet::from([target.id(), deletion.id()]))
            .unwrap();
        assert_eq!(
            backend
                .read_facts(&EventLookup::default())
                .unwrap()
                .deletions,
            facts.deletions
        );
    }
}
