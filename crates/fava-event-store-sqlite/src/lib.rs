//! SQLite physical storage for event records and support facts.
#![doc = include_str!("../README.md")]

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use fava_event_model::{EventRecord, Names, Supporting, matches_filter};
use fava_event_store::StoreBackend;
use nostr::prelude::{EventId, Filter, Kind};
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

/// One SQLite database holding physical records and their selection support.
#[derive(Clone)]
pub struct SqliteStoreBackend {
    connection: Arc<Mutex<Connection>>,
}

impl SqliteStoreBackend {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteStoreError> {
        let connection = Connection::open(path)?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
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

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        for record in records {
            let existing = transaction
                .query_row(
                    "SELECT record FROM records WHERE id = ?1",
                    [record.id().as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            let record = match existing {
                Some(existing) => merge_record(serde_json::from_str(&existing)?, record),
                None => record.clone(),
            };
            let event = record.event();
            transaction.execute(
                "INSERT INTO records (id, record) VALUES (?1, ?2) \
                 ON CONFLICT(id) DO UPDATE SET record = excluded.record",
                params![
                    record.id().as_bytes().as_slice(),
                    serde_json::to_string(&record)?
                ],
            )?;
            if event.kind == Kind::EventDeletion {
                transaction.execute(
                    "INSERT INTO deletion_facts (id, event) VALUES (?1, ?2) \
                     ON CONFLICT(id) DO UPDATE SET event = excluded.event",
                    params![
                        event.id.as_bytes().as_slice(),
                        serde_json::to_string(event)?
                    ],
                )?;
            }
            if let Some(coordinate) = event.coordinate() {
                transaction.execute(
                    "INSERT INTO coordinate_facts (coordinate, event) VALUES (?1, ?2) \
                     ON CONFLICT(coordinate) DO UPDATE SET event = excluded.event",
                    params![
                        serde_json::to_string(&coordinate)?,
                        serde_json::to_string(event)?
                    ],
                )?;
            }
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
        records.sort_by(|left, right| {
            right
                .event()
                .created_at
                .cmp(&left.event().created_at)
                .then_with(|| left.id().cmp(&right.id()))
        });
        Ok(records)
    }

    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error> {
        let connection = self.connection();
        let mut support = Supporting::default();
        for id in &names.ids {
            let record = connection
                .query_row(
                    "SELECT record FROM records WHERE id = ?1",
                    [id.as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(record) = record {
                let record: EventRecord = serde_json::from_str(&record)?;
                support.events.insert(*id, Arc::clone(record.event()));
                support.relays.insert(*id, record.relays().clone());
            }
        }

        let mut deletions = connection.prepare("SELECT event FROM deletion_facts")?;
        let mut rows = deletions.query([])?;
        while let Some(row) = rows.next()? {
            support
                .deletions
                .push(Arc::new(serde_json::from_str(&row.get::<_, String>(0)?)?));
        }

        for coordinate in &names.addresses {
            let event = connection
                .query_row(
                    "SELECT event FROM coordinate_facts WHERE coordinate = ?1",
                    [serde_json::to_string(coordinate)?],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(event) = event {
                support
                    .newest
                    .insert(coordinate.clone(), Arc::new(serde_json::from_str(&event)?));
            }
        }
        Ok(support)
    }

    fn count(&self) -> Result<u64, Self::Error> {
        let connection = self.connection();
        let count: i64 =
            connection.query_row("SELECT COUNT(*) FROM records", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        let connection = self.connection();
        Ok(connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM records WHERE id = ?1)",
            [id.as_bytes().as_slice()],
            |row| row.get(0),
        )?)
    }

    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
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

fn merge_record(held: EventRecord, incoming: &EventRecord) -> EventRecord {
    let event = if held.event().sig.is_none() && incoming.event().sig.is_some() {
        Arc::clone(incoming.event())
    } else {
        Arc::clone(held.event())
    };
    let mut relays = held.relays().clone();
    for (relay, incoming) in incoming.relays() {
        relays
            .entry(relay.clone())
            .and_modify(|known| {
                if incoming > known {
                    *known = *incoming;
                }
            })
            .or_insert(*incoming);
    }
    EventRecord::new(event, relays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use fava_event_model::Event;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl, Tag, Timestamp};

    fn event(
        keys: &Keys,
        kind: Kind,
        created_at: u64,
        tags: impl IntoIterator<Item = Tag>,
    ) -> Event {
        EventBuilder::new(kind, "")
            .tags(tags)
            .custom_created_at(Timestamp::from_secs(created_at))
            .finalize(keys)
            .unwrap()
            .into()
    }

    fn record(event: Event) -> EventRecord {
        EventRecord::new(
            Arc::new(event),
            BTreeMap::from([
                (RelayUrl::parse("wss://intended.example").unwrap(), None),
                (
                    RelayUrl::parse("wss://observed.example").unwrap(),
                    Some(Timestamp::from_secs(2)),
                ),
            ]),
        )
    }

    fn temporary_database_path() -> std::path::PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);

        std::env::temp_dir().join(format!(
            "fava-event-store-sqlite-{}-{}.db",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ))
    }

    #[test]
    fn opens_the_current_schema_twice() {
        let path = temporary_database_path();
        let first = SqliteStoreBackend::open(&path).unwrap();
        let second = SqliteStoreBackend::open(&path).unwrap();

        drop((first, second));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn stores_full_unsigned_records_and_their_relay_timestamps() {
        let store = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = event(&Keys::generate(), Kind::TextNote, 1, []);
        let unsigned = Event {
            sig: None,
            ..signed
        };
        let record = record(unsigned);

        store.write(std::slice::from_ref(&record)).unwrap();

        assert_eq!(
            store.read(&[Filter::new().id(record.id())]).unwrap(),
            vec![record.clone()]
        );
        let named = store
            .read_named(&Names {
                ids: BTreeSet::from([record.id()]),
                addresses: BTreeSet::new(),
            })
            .unwrap();
        assert_eq!(named.events.get(&record.id()), Some(record.event()));
        assert_eq!(named.relays.get(&record.id()), Some(record.relays()));
        assert_eq!(store.count().unwrap(), 1);
        assert!(store.contains(&record.id()).unwrap());

        store.remove(&BTreeSet::from([record.id()])).unwrap();
        assert_eq!(store.count().unwrap(), 0);
        assert!(!store.contains(&record.id()).unwrap());
    }

    #[test]
    fn writing_a_known_id_keeps_its_signed_body_and_relay_facts() {
        let store = SqliteStoreBackend::open(":memory:").unwrap();
        let signed = event(&Keys::generate(), Kind::TextNote, 1, []);
        let signed_record = record(signed.clone());
        let additional = RelayUrl::parse("wss://additional.example").unwrap();
        let unsigned_record = EventRecord::new(
            Arc::new(Event {
                sig: None,
                ..signed
            }),
            BTreeMap::from([(additional.clone(), Some(Timestamp::from_secs(3)))]),
        );

        store.write(std::slice::from_ref(&signed_record)).unwrap();
        store.write(std::slice::from_ref(&unsigned_record)).unwrap();

        let stored = store
            .read(&[Filter::new().id(signed_record.id())])
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(stored.event().sig, signed_record.event().sig);
        assert_eq!(
            stored.relays().get(&additional),
            Some(&Some(Timestamp::from_secs(3)))
        );
        assert!(
            signed_record
                .relays()
                .iter()
                .all(|(relay, seen)| stored.relays().get(relay) == Some(seen))
        );
    }

    #[test]
    fn retirement_keeps_deletion_and_last_coordinate_facts() {
        let store = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let old = record(event(&keys, Kind::Metadata, 1, []));
        let new = record(event(&keys, Kind::Metadata, 2, []));
        let deletion = record(event(&keys, Kind::EventDeletion, 3, [Tag::event(old.id())]));
        let coordinate = old.event().coordinate().unwrap();
        store
            .write(&[old.clone(), new.clone(), deletion.clone()])
            .unwrap();
        store
            .remove(&BTreeSet::from([old.id(), new.id(), deletion.id()]))
            .unwrap();

        let support = store
            .read_named(&Names {
                ids: BTreeSet::new(),
                addresses: BTreeSet::from([coordinate.clone()]),
            })
            .unwrap();

        assert_eq!(support.deletions, vec![Arc::clone(deletion.event())]);
        assert_eq!(support.newest.get(&coordinate), Some(new.event()));
    }

    #[test]
    fn coordinate_facts_follow_events_write_order() {
        let store = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let newer = record(event(&keys, Kind::Metadata, 2, []));
        let older = record(event(&keys, Kind::Metadata, 1, []));
        let coordinate = newer.event().coordinate().unwrap();

        store.write(std::slice::from_ref(&newer)).unwrap();
        store.write(std::slice::from_ref(&older)).unwrap();

        let support = store
            .read_named(&Names {
                ids: BTreeSet::new(),
                addresses: BTreeSet::from([coordinate.clone()]),
            })
            .unwrap();

        assert_eq!(support.newest.get(&coordinate), Some(older.event()));
    }

    #[test]
    #[allow(deprecated)]
    fn read_reuses_candidate_bodies_without_reselecting_them_by_id() {
        use fava_event_store::{EventCache, EventStore};

        static BY_ID_SELECTS: AtomicUsize = AtomicUsize::new(0);
        static TOTAL_STATEMENTS: AtomicUsize = AtomicUsize::new(0);

        fn trace(sql: &str) {
            TOTAL_STATEMENTS.fetch_add(1, Ordering::SeqCst);
            if sql.contains("FROM records WHERE id") {
                BY_ID_SELECTS.fetch_add(1, Ordering::SeqCst);
            }
        }

        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let plain_a = record(event(&keys, Kind::TextNote, 1, []));
        let plain_b = record(event(&keys, Kind::TextNote, 2, []));
        let addressable = record(event(&keys, Kind::Metadata, 3, []));
        let deletion = record(event(
            &keys,
            Kind::EventDeletion,
            4,
            [Tag::event(plain_a.id())],
        ));
        let coordinate = addressable.event().coordinate().unwrap();
        backend
            .write(&[
                plain_a.clone(),
                plain_b.clone(),
                addressable.clone(),
                deletion.clone(),
            ])
            .unwrap();

        BY_ID_SELECTS.store(0, Ordering::SeqCst);
        TOTAL_STATEMENTS.store(0, Ordering::SeqCst);
        backend.connection().trace(Some(trace));

        let store = EventStore::new(backend.clone());
        let read = store.read(&[Filter::new()]);

        assert_eq!(read.records.len(), 4);
        assert_eq!(
            BY_ID_SELECTS.load(Ordering::SeqCst),
            0,
            "a candidate's body must not be re-SELECTed by id once the candidate read already holds it",
        );
        // 1 candidate scan + 1 deletion-facts scan + 1 coordinate lookup (one distinct address).
        assert_eq!(TOTAL_STATEMENTS.load(Ordering::SeqCst), 3);
        assert_eq!(read.support.deletions, vec![Arc::clone(deletion.event())]);
        assert_eq!(
            read.support.newest.get(&coordinate),
            Some(addressable.event())
        );
        assert!(read.support.events.is_empty());
        assert!(read.support.relays.is_empty());
    }

    #[test]
    #[allow(deprecated)]
    fn read_named_still_scans_deletion_facts_with_no_candidates() {
        static TOTAL_STATEMENTS: AtomicUsize = AtomicUsize::new(0);

        fn trace(_: &str) {
            TOTAL_STATEMENTS.fetch_add(1, Ordering::SeqCst);
        }

        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let deletion = record(event(&keys, Kind::EventDeletion, 1, []));
        backend.write(std::slice::from_ref(&deletion)).unwrap();

        TOTAL_STATEMENTS.store(0, Ordering::SeqCst);
        backend.connection().trace(Some(trace));

        let support = backend.read_named(&Names::default()).unwrap();

        assert_eq!(support.deletions, vec![Arc::clone(deletion.event())]);
        assert_eq!(TOTAL_STATEMENTS.load(Ordering::SeqCst), 1);
    }
}
