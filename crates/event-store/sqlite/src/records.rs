use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::EventWithRelays;
use fava_primitives::{
    Event, EventId, FilterSnapshot, PreparedEvent, PublicKey, RelayUrl, Signature, Timestamp,
};
use rusqlite::{
    Connection, OptionalExtension, limits::Limit, params, params_from_iter, types::Value,
};

use crate::values;

pub fn write(connection: &Connection, record: &EventWithRelays) -> rusqlite::Result<()> {
    let event = &*record.event;
    let expires_at = event.tags.expiration().map(values::timestamp);
    let inserted = connection
        .prepare_cached(
            "INSERT OR IGNORE INTO events (id, pubkey, created_at, kind, content, sig, tags, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            event.id.as_bytes(),
            event.pubkey.as_bytes(),
            values::timestamp(event.created_at),
            event.kind,
            event.content,
            event.sig.as_ref().map(Signature::as_bytes),
            serde_json::to_string(&event.tags)
                .map_err(|error| { rusqlite::Error::ToSqlConversionFailure(Box::new(error)) })?,
            expires_at,
        ])?;
    if inserted != 0 {
        let seq = connection.last_insert_rowid();
        let mut insert = connection.prepare_cached(
            "INSERT OR IGNORE INTO event_tags (name, value, event_seq) VALUES (?1, ?2, ?3)",
        )?;
        for (letter, value) in PreparedEvent::new(event).tag_values() {
            insert.execute(params![letter.to_string(), value, seq])?;
        }
    } else if let Some(signature) = event.sig {
        connection
            .prepare_cached("UPDATE events SET sig = ?2 WHERE id = ?1 AND sig IS NULL")?
            .execute(params![event.id.as_bytes(), signature.as_bytes()])?;
    }
    let mut associate = connection.prepare_cached(
        "INSERT OR IGNORE INTO event_relays (event_seq, relay)
         SELECT seq, ?2 FROM events WHERE id = ?1",
    )?;
    for relay in &record.relays {
        associate.execute(params![event.id.as_bytes(), relay.as_str()])?;
    }
    Ok(())
}

pub fn read(
    connection: &Connection,
    filters: &[FilterSnapshot],
) -> rusqlite::Result<Vec<EventWithRelays>> {
    let maximum = usize::try_from(connection.limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER)?)
        .expect("SQLite variable limit is nonnegative");
    let now = Timestamp::now();
    let mut pending = filters.to_vec();
    let mut loaded = BTreeMap::new();
    let mut seqs = BTreeMap::new();
    while let Some(filter) = pending.pop() {
        if filter.matches_nothing() {
            continue;
        }
        let (sql, parameters) = query(&filter, now);
        if parameters.len() > maximum {
            let (left, right) = split(filter);
            pending.extend([left, right]);
            continue;
        }
        let mut statement = connection.prepare_cached(&sql)?;
        let mut rows = statement.query(params_from_iter(parameters.iter()))?;
        while let Some(row) = rows.next()? {
            let id = values::blob(row, 1, |bytes| {
                Ok(EventId::from_byte_array(bytes.try_into()?))
            })?;
            if let std::collections::btree_map::Entry::Vacant(entry) = loaded.entry(id) {
                let event = event_fields(row, id)?;
                seqs.insert(row.get::<_, i64>(0)?, id);
                entry.insert(Loaded {
                    event,
                    relays: BTreeSet::new(),
                });
            }
        }
    }
    let seqs: Vec<_> = seqs.into_iter().collect();
    for chunk in seqs.chunks(maximum) {
        hydrate(connection, chunk, &mut loaded)?;
    }
    Ok(loaded
        .into_values()
        .map(|Loaded { event, relays }| EventWithRelays {
            event: Arc::new(event),
            relays,
        })
        .collect())
}

fn alternatives(
    sql: &mut Vec<String>,
    parameters: &mut Vec<Value>,
    column: &str,
    values: Vec<Value>,
) {
    if values.is_empty() {
        return;
    }
    sql.push(format!(
        "{column} IN ({})",
        vec!["?"; values.len()].join(",")
    ));
    parameters.extend(values);
}

fn query(filter: &FilterSnapshot, now: Timestamp) -> (String, Vec<Value>) {
    let mut conditions = Vec::new();
    let mut parameters = Vec::new();
    alternatives(
        &mut conditions,
        &mut parameters,
        "id",
        filter
            .ids
            .iter()
            .flatten()
            .map(|id| Value::Blob(id.as_bytes().to_vec()))
            .collect(),
    );
    alternatives(
        &mut conditions,
        &mut parameters,
        "pubkey",
        filter
            .authors
            .iter()
            .flatten()
            .map(|author| Value::Blob(author.as_bytes().to_vec()))
            .collect(),
    );
    alternatives(
        &mut conditions,
        &mut parameters,
        "kind",
        filter
            .kinds
            .iter()
            .flatten()
            .map(|kind| Value::Integer(i64::from(*kind)))
            .collect(),
    );
    for (column, bound) in [
        ("created_at >= ?", filter.since),
        ("created_at <= ?", filter.until),
    ] {
        if let Some(bound) = bound {
            conditions.push(column.to_owned());
            parameters.push(Value::Blob(values::timestamp(bound).to_vec()));
        }
    }
    for (letter, values) in &filter.generic_tags {
        conditions.push(format!(
            "seq IN (SELECT event_seq FROM event_tags WHERE name = ? AND value IN ({}))",
            vec!["?"; values.len()].join(",")
        ));
        parameters.push(Value::Text(letter.to_string()));
        parameters.extend(values.iter().cloned().map(Value::Text));
    }
    conditions.push("(expires_at IS NULL OR expires_at >= ?)".to_owned());
    parameters.push(Value::Blob(values::timestamp(now).to_vec()));
    let mut sql = format!("SELECT {EVENT_COLUMNS} FROM events");
    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    if let Some(limit) = filter.limit {
        // The newest `limit` matches, breaking equal-timestamp ties by ascending event ID
        // (matching `fava-event-store-memory` and NIP-01). The `(..., created_at DESC, id ASC)`
        // indexes serve this order directly without a temporary sort.
        sql.push_str(" ORDER BY created_at DESC, id ASC LIMIT ?");
        parameters.push(Value::Integer(i64::try_from(limit).unwrap_or(i64::MAX)));
    }
    (sql, parameters)
}

// Distribute one alternative set over two otherwise identical filters. This preserves
// conjunctions between dimensions while keeping each statement within SQLite's own limit.
fn split(mut filter: FilterSnapshot) -> (FilterSnapshot, FilterSnapshot) {
    let fields = [
        filter.ids.as_ref().map_or(0, BTreeSet::len),
        filter.authors.as_ref().map_or(0, BTreeSet::len),
        filter.kinds.as_ref().map_or(0, BTreeSet::len),
    ];
    let mut largest = fields
        .into_iter()
        .enumerate()
        .max_by_key(|(_, size)| *size)
        .unwrap();
    let mut tag = None;
    for (letter, values) in &filter.generic_tags {
        if values.len() > largest.1 {
            largest = (3, values.len());
            tag = Some(*letter);
        }
    }
    let mut right = filter.clone();
    match largest.0 {
        0 => right.ids = Some(split_set(filter.ids.as_mut().unwrap())),
        1 => right.authors = Some(split_set(filter.authors.as_mut().unwrap())),
        2 => right.kinds = Some(split_set(filter.kinds.as_mut().unwrap())),
        _ => {
            let letter = tag.unwrap();
            right.generic_tags.insert(
                letter,
                split_set(filter.generic_tags.get_mut(&letter).unwrap()),
            );
        }
    }
    (filter, right)
}

fn split_set<T: Ord + Clone>(values: &mut BTreeSet<T>) -> BTreeSet<T> {
    let middle = values.iter().nth(values.len() / 2).unwrap().clone();
    values.split_off(&middle)
}

struct Loaded {
    event: Event,
    relays: BTreeSet<RelayUrl>,
}

const EVENT_COLUMNS: &str = "seq, id, pubkey, created_at, kind, content, sig, tags";

fn event_fields(row: &rusqlite::Row<'_>, id: EventId) -> rusqlite::Result<Event> {
    Ok(Event {
        id,
        pubkey: values::blob(row, 2, |bytes| {
            Ok(PublicKey::from_byte_array(bytes.try_into()?))
        })?,
        created_at: values::read_timestamp(row, 3)?,
        kind: row.get::<_, u16>(4)?,
        tags: serde_json::from_str(&row.get::<_, String>(7)?).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                7,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?,
        content: row.get(5)?,
        sig: if matches!(row.get_ref(6)?, rusqlite::types::ValueRef::Null) {
            None
        } else {
            Some(values::blob(row, 6, |bytes| {
                Ok(Signature::from_byte_array(bytes.try_into()?))
            })?)
        },
    })
}

// Deletes the event, its relay associations (by cascade) and its searchable tag rows, which
// have no foreign key because cascading from the event would scan the tag primary key.
pub fn remove(connection: &Connection, id: &EventId) -> rusqlite::Result<()> {
    let found = connection
        .prepare_cached(&format!("SELECT {EVENT_COLUMNS} FROM events WHERE id = ?1"))?
        .query_row([id.as_bytes().as_slice()], |row| {
            Ok((row.get::<_, i64>(0)?, event_fields(row, *id)?))
        })
        .optional()?;
    let Some((seq, event)) = found else {
        return Ok(());
    };
    let mut delete = connection.prepare_cached(
        "DELETE FROM event_tags WHERE name = ?1 AND value = ?2 AND event_seq = ?3",
    )?;
    for (letter, value) in PreparedEvent::new(&event).tag_values() {
        delete.execute(params![letter.to_string(), value, seq])?;
    }
    connection
        .prepare_cached("DELETE FROM events WHERE seq = ?1")?
        .execute([seq])?;
    Ok(())
}

fn hydrate(
    connection: &Connection,
    events: &[(i64, EventId)],
    loaded: &mut BTreeMap<EventId, Loaded>,
) -> rusqlite::Result<()> {
    let placeholders = vec!["?"; events.len()].join(",");
    let mut statement = connection.prepare_cached(&format!(
        "SELECT event_seq, relay FROM event_relays WHERE event_seq IN ({placeholders})"
    ))?;
    for association in
        statement.query_map(params_from_iter(events.iter().map(|(seq, _)| seq)), |row| {
            let seq: i64 = row.get(0)?;
            let id = events[events.binary_search_by_key(&seq, |(seq, _)| *seq).unwrap()].1;
            let relay: String = row.get(1)?;
            let relay = RelayUrl::parse(&relay).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?;
            Ok((id, relay))
        })?
    {
        let (id, relay) = association?;
        loaded.get_mut(&id).unwrap().relays.insert(relay);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteStoreBackend;
    use fava_event_builder::EventBuilder;
    use fava_event_model::EventChange;
    use fava_event_store::StoreBackend;
    use fava_primitives::{KIND_METADATA, KIND_TEXT_NOTE, matches_filter};
    use fava_primitives::{SingleLetterTag, Tag, Timestamp};
    use fava_test_support::TestAccount;
    use rusqlite::trace::{TraceEvent, TraceEventCodes};
    use std::cell::{Cell, RefCell};
    use std::sync::mpsc;

    thread_local! {
        static SELECTS: Cell<usize> = const { Cell::new(0) };
        static READ_HANDOFF: RefCell<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = const { RefCell::new(None) };
    }

    fn count_selects(event: TraceEvent<'_>) {
        if let TraceEvent::Stmt(_, sql) = event
            && sql.trim_start().starts_with("SELECT")
        {
            SELECTS.with(|count| count.set(count.get() + 1));
        }
    }

    fn update_associations_after_candidates(event: TraceEvent<'_>) {
        if let TraceEvent::Profile(statement, _) = event
            && statement.sql().starts_with(
                "SELECT seq, id, pubkey, created_at, kind, content, sig, tags FROM events",
            )
            && let Some((ready, completed)) =
                READ_HANDOFF.with(|handoff| handoff.borrow_mut().take())
        {
            ready.send(()).unwrap();
            completed
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
        }
    }

    async fn event(account: &TestAccount, kind: u16, at: u64, tags: Vec<Tag>) -> EventWithRelays {
        EventWithRelays {
            event: Arc::new(
                account
                    .sign(
                        EventBuilder::new()
                            .kind(kind)
                            .set_content("Unicode 🦀, quotes \" and \0")
                            .created_at(Timestamp::from_secs(at))
                            .add_tags(tags)
                            .finalize(account.public_key())
                            .unwrap(),
                    )
                    .await,
            ),
            relays: Default::default(),
        }
    }

    fn ids(records: &[EventWithRelays]) -> BTreeSet<EventId> {
        records.iter().map(EventWithRelays::id).collect()
    }

    fn put(backend: &SqliteStoreBackend, records: impl IntoIterator<Item = EventWithRelays>) {
        for record in records {
            backend
                .write(&[EventChange {
                    event: Some(record),
                    ..Default::default()
                }])
                .unwrap();
        }
    }

    #[tokio::test]
    async fn parsed_fields_tags_and_full_unsigned_times_roundtrip() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let record = event(
            &author,
            65535,
            u64::MAX,
            vec![
                Tag::parse(["odd", "", "third", "fourth"]).unwrap(),
                Tag::parse(["t", "a", "a"]).unwrap(),
                Tag::parse(["t", "a", "a"]).unwrap(),
                Tag::parse(["alone"]).unwrap(),
                Tag::parse(["T", "Upper"]).unwrap(),
            ],
        )
        .await;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let record = EventWithRelays {
            event: Arc::clone(&record.event),
            relays: [relay].into(),
        };
        put(&backend, [record.clone()]);
        assert_eq!(
            backend.read(&[FilterSnapshot::new()]).unwrap().as_slice(),
            std::slice::from_ref(&record)
        );
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().since(Timestamp::from_secs(u64::MAX))])
                .unwrap(),
            [record]
        );
        assert!(
            backend
                .read(&[FilterSnapshot::new().until(Timestamp::from_secs(u64::MAX - 1))])
                .unwrap()
                .is_empty()
        );
        let connection = backend.connection.lock().unwrap();
        assert_eq!(connection.query_row("SELECT typeof(id), typeof(pubkey), typeof(created_at), typeof(sig) FROM events", [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))).unwrap(),
            ("blob".into(), "blob".into(), "blob".into(), "blob".into()));
    }

    #[tokio::test]
    async fn indexed_sql_matches_model_filter_conjunctions_and_unions() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let authors: Vec<_> = (0..5)
            .map(|index| TestAccount::new(&format!("author{index}")))
            .collect();
        let mut records = Vec::new();
        for index in 0..80 {
            records.push(
                event(
                    &authors[index % 5],
                    if index % 2 == 0 {
                        KIND_TEXT_NOTE
                    } else {
                        KIND_METADATA
                    },
                    index as u64,
                    vec![
                        Tag::parse(["t", if index % 3 == 0 { "rust" } else { "nostr" }]).unwrap(),
                        Tag::parse(["x", "only-x"]).unwrap(),
                        Tag::parse(["y", "only-y"]).unwrap(),
                        Tag::parse(["T", "Upper"]).unwrap(),
                        Tag::parse(["z", "quote' _ ?"]).unwrap(),
                    ],
                )
                .await,
            );
        }
        put(&backend, records.clone());
        let mut empty = FilterSnapshot::new();
        empty.ids = Some(BTreeSet::new());
        empty.authors = Some(BTreeSet::new());
        empty.kinds = Some(BTreeSet::new());
        let mut impossible = FilterSnapshot::new();
        impossible
            .generic_tags
            .insert(SingleLetterTag::LOWERCASE_T, BTreeSet::new());
        let letter = |letter| SingleLetterTag::from_char(letter).unwrap();
        let cases = vec![
            vec![],
            vec![FilterSnapshot::new()],
            vec![empty],
            vec![impossible],
            vec![
                FilterSnapshot::new().id(records[3].id()),
                FilterSnapshot::new().id(records[3].id()),
            ],
            vec![
                FilterSnapshot::new()
                    .authors([authors[0].public_key(), authors[2].public_key()])
                    .kind(KIND_TEXT_NOTE)
                    .since(Timestamp::from_secs(10))
                    .until(Timestamp::from_secs(60))
                    .hashtags(["rust", "missing"]),
            ],
            vec![
                FilterSnapshot::new().hashtag("rust"),
                FilterSnapshot::new().author(authors[4].public_key()),
            ],
            vec![FilterSnapshot::new().custom_tag(letter('x'), "only-y")],
            vec![
                FilterSnapshot::new()
                    .custom_tag(letter('x'), "only-x")
                    .custom_tag(letter('y'), "only-y"),
            ],
            vec![FilterSnapshot::new().custom_tag(SingleLetterTag::UPPERCASE_T, "Upper")],
            vec![FilterSnapshot::new().custom_tag(letter('z'), "quote' _ ?")],
            vec![
                FilterSnapshot::new()
                    .since(Timestamp::from_secs(60))
                    .until(Timestamp::from_secs(10)),
            ],
        ];
        for filters in cases {
            let expected = records
                .iter()
                .filter(|record| {
                    filters
                        .iter()
                        .any(|filter| matches_filter(&record.event, filter))
                })
                .cloned()
                .collect::<Vec<_>>();
            assert_eq!(
                ids(&backend.read(&filters).unwrap()),
                ids(&expected),
                "{filters:?}"
            );
        }
    }

    #[tokio::test]
    async fn selective_filter_plans_use_event_and_tag_indexes() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let record = event(&author, KIND_TEXT_NOTE, 1, vec![Tag::hashtag("rust")]).await;
        put(&backend, [record.clone()]);
        let connection = backend.connection.lock().unwrap();
        for (filter, index) in [
            (
                FilterSnapshot::new().id(record.id()),
                "sqlite_autoindex_events_1",
            ),
            (
                FilterSnapshot::new()
                    .author(author.public_key())
                    .kind(KIND_TEXT_NOTE),
                "events_author_kind_time",
            ),
            (
                FilterSnapshot::new().kind(KIND_TEXT_NOTE),
                "events_kind_time",
            ),
            (
                FilterSnapshot::new().since(Timestamp::from_secs(1)),
                "events_time",
            ),
            (
                FilterSnapshot::new().hashtag("rust"),
                "event_tags USING PRIMARY KEY",
            ),
        ] {
            let (sql, parameters) = query(&filter, Timestamp::now());
            let plan = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap()
                .query_map(params_from_iter(parameters), |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
                .join("\n");
            assert!(plan.contains(index), "{filter:?}: {plan}");
            assert!(!plan.contains("SCAN events"), "{filter:?}: {plan}");
        }
    }

    #[tokio::test]
    async fn limited_reads_return_the_newest_and_use_time_indexes() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let mut records = Vec::new();
        for at in 1..=6 {
            records.push(event(&author, KIND_TEXT_NOTE, at, vec![Tag::hashtag("rust")]).await);
        }
        put(&backend, records.clone());
        let newest = |count: usize| {
            records
                .iter()
                .rev()
                .take(count)
                .map(EventWithRelays::id)
                .collect::<BTreeSet<_>>()
        };
        for filter in [
            FilterSnapshot::new().limit(2),
            FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(2),
            FilterSnapshot::new().hashtag("rust").limit(2),
        ] {
            assert_eq!(
                ids(&backend.read(std::slice::from_ref(&filter)).unwrap()),
                newest(2),
                "{filter:?}"
            );
        }
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().limit(0)])
                .unwrap()
                .len(),
            0
        );
        let connection = backend.connection.lock().unwrap();
        for (filter, index) in [
            (
                FilterSnapshot::new().limit(2),
                "SCAN events USING INDEX events_time",
            ),
            (
                FilterSnapshot::new().kind(KIND_TEXT_NOTE).limit(2),
                "events_kind_time",
            ),
            (
                FilterSnapshot::new()
                    .author(author.public_key())
                    .kind(KIND_TEXT_NOTE)
                    .limit(2),
                "events_author_kind_time",
            ),
        ] {
            let (sql, parameters) = query(&filter, Timestamp::now());
            let plan = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap()
                .query_map(params_from_iter(parameters), |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
                .join("\n");
            assert!(plan.contains(index), "{filter:?}: {plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{filter:?}: {plan}");
        }
    }

    #[tokio::test]
    async fn overlapping_candidate_filters_hydrate_each_complete_record_once() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let alice = TestAccount::new("alice");
        let bob = TestAccount::new("bob");
        let first = event(
            &alice,
            KIND_TEXT_NOTE,
            1,
            vec![
                Tag::hashtag("rust"),
                Tag::parse(["odd", "kept", "third"]).unwrap(),
            ],
        )
        .await;
        let first = EventWithRelays {
            event: Arc::clone(&first.event),
            relays: [
                RelayUrl::parse("wss://one.example").unwrap(),
                RelayUrl::parse("wss://two.example").unwrap(),
            ]
            .into(),
        };
        let second = event(&bob, KIND_TEXT_NOTE, 2, vec![Tag::hashtag("rust")]).await;
        let excluded = event(&alice, KIND_METADATA, 3, vec![Tag::hashtag("other")]).await;
        put(&backend, [first.clone(), second.clone(), excluded]);
        let filters = [
            FilterSnapshot::new()
                .author(alice.public_key())
                .kind(KIND_TEXT_NOTE),
            FilterSnapshot::new().hashtag("rust"),
            FilterSnapshot::new().id(first.id()),
        ];
        backend
            .connection
            .lock()
            .unwrap()
            .trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(count_selects))
            .unwrap();
        SELECTS.with(|count| count.set(0));
        let selected = backend.read(&filters).unwrap();
        let mut expected = vec![first, second];
        expected.sort_by_key(EventWithRelays::id);
        assert_eq!(selected, expected);
        SELECTS.with(|count| {
            assert!(
                count.get() <= 5,
                "{} SQL reads for 3 overlapping filters",
                count.get()
            )
        });
    }

    #[tokio::test]
    async fn broad_reads_hydrate_selected_events_in_sets_without_per_event_queries() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let mut records = Vec::new();
        for at in 0..80 {
            records.push(
                event(
                    &author,
                    KIND_TEXT_NOTE,
                    at,
                    vec![
                        Tag::hashtag("rust"),
                        Tag::parse(["unknown", "kept", "all fields"]).unwrap(),
                    ],
                )
                .await,
            );
        }
        put(&backend, records.clone());
        backend
            .connection
            .lock()
            .unwrap()
            .trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(count_selects))
            .unwrap();
        SELECTS.with(|count| count.set(0));
        assert_eq!(
            ids(&backend
                .read(&[FilterSnapshot::new().author(author.public_key())])
                .unwrap()),
            ids(&records)
        );
        SELECTS.with(|count| assert!(count.get() <= 3, "{} SQL reads for 80 events", count.get()));
        SELECTS.with(|count| count.set(0));
        put(&backend, records);
        SELECTS.with(|count| {
            assert_eq!(
                count.get(),
                0,
                "duplicate arrivals do not load stored history"
            )
        });
    }

    #[tokio::test]
    async fn set_hydration_uses_one_snapshot_when_another_connection_commits() {
        let path = std::env::temp_dir().join(format!(
            "fava-sqlite-snapshot-{}-{}.sqlite",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let backend = SqliteStoreBackend::open(&path).unwrap();
        // WAL permits the fixture's second connection to commit while this read holds a snapshot.
        let original = event(
            &TestAccount::new("author"),
            KIND_TEXT_NOTE,
            1,
            vec![Tag::hashtag("rust")],
        )
        .await;
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let original = EventWithRelays {
            event: Arc::clone(&original.event),
            relays: [relay.clone()].into(),
        };
        put(&backend, [original.clone()]);
        let writer = SqliteStoreBackend::open(&path).unwrap();
        let other = RelayUrl::parse("wss://other.example").unwrap();
        let updated = EventWithRelays {
            event: Arc::clone(&original.event),
            relays: [relay, other].into(),
        };
        let (ready, start) = mpsc::channel();
        let (completed, done) = mpsc::channel();
        let task = std::thread::spawn(move || {
            start
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
            put(&writer, [updated.clone()]);
            completed.send(()).unwrap();
            updated
        });
        READ_HANDOFF.with(|handoff| *handoff.borrow_mut() = Some((ready, done)));
        backend
            .reader
            .lock()
            .unwrap()
            .trace_v2(
                TraceEventCodes::SQLITE_TRACE_PROFILE,
                Some(update_associations_after_candidates),
            )
            .unwrap();
        let selected = backend
            .read(&[FilterSnapshot::new().id(original.id())])
            .unwrap();
        assert_eq!(selected, [original]);
        let updated = task.join().unwrap();
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().id(updated.id())])
                .unwrap(),
            [updated]
        );
        drop(backend);
        std::fs::remove_file(path).unwrap();
    }

    #[tokio::test]
    async fn oversized_alternatives_split_without_weakening_other_conditions() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let authors: Vec<_> = (0..70)
            .map(|index| TestAccount::new(&format!("author{index}")))
            .collect();
        let included = event(
            &authors[30],
            KIND_TEXT_NOTE,
            20,
            vec![Tag::hashtag("wanted")],
        )
        .await;
        let wrong_kind = event(
            &authors[40],
            KIND_METADATA,
            20,
            vec![Tag::hashtag("wanted")],
        )
        .await;
        let wrong_tag = event(
            &authors[50],
            KIND_TEXT_NOTE,
            20,
            vec![Tag::hashtag("other")],
        )
        .await;
        put(&backend, [included.clone(), wrong_kind, wrong_tag]);
        backend
            .connection
            .lock()
            .unwrap()
            .set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 16)
            .unwrap();
        let by_author = FilterSnapshot::new()
            .authors(authors.iter().map(TestAccount::public_key))
            .kind(KIND_TEXT_NOTE)
            .hashtag("wanted")
            .since(Timestamp::from_secs(20));
        let mut values: Vec<_> = (0..70).map(|i| format!("not-{i}")).collect();
        values.push("wanted".into());
        let by_tag = FilterSnapshot::new()
            .author(authors[30].public_key())
            .hashtags(values)
            .kind(KIND_TEXT_NOTE);
        assert_eq!(backend.read(&[by_author, by_tag]).unwrap(), [included]);
    }

    #[tokio::test]
    async fn expired_events_are_filtered_before_limit_and_stored_as_blob() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let author = TestAccount::new("author");
        let expired_newest = event(
            &author,
            KIND_TEXT_NOTE,
            50,
            vec![Tag::expiration(Timestamp::from_secs(1))],
        )
        .await;
        let expired_second = event(
            &author,
            KIND_TEXT_NOTE,
            40,
            vec![Tag::expiration(Timestamp::from_secs(2))],
        )
        .await;
        let live_future = event(
            &author,
            KIND_TEXT_NOTE,
            30,
            vec![Tag::expiration(Timestamp::from_secs(u64::MAX))],
        )
        .await;
        let live_plain = event(&author, KIND_TEXT_NOTE, 20, vec![]).await;
        let live_oldest = event(&author, KIND_TEXT_NOTE, 10, vec![]).await;
        put(
            &backend,
            [
                expired_newest.clone(),
                expired_second.clone(),
                live_future.clone(),
                live_plain.clone(),
                live_oldest.clone(),
            ],
        );

        let connection = backend.connection.lock().unwrap();
        assert_eq!(
            connection
                .query_row(
                    "SELECT typeof(expires_at) FROM events WHERE id = ?1",
                    [expired_newest.id().as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "blob"
        );
        assert_eq!(
            connection
                .query_row(
                    "SELECT typeof(expires_at) FROM events WHERE id = ?1",
                    [live_plain.id().as_bytes().as_slice()],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "null"
        );
        drop(connection);

        // Two newest rows are expired, so limit(2) must still return 2 live events.
        assert_eq!(
            ids(&backend.read(&[FilterSnapshot::new().limit(2)]).unwrap()),
            ids(&[live_future.clone(), live_plain.clone()])
        );
        // Expired events are also excluded from ID lookups.
        assert!(
            backend
                .read(&[FilterSnapshot::new().id(expired_newest.id())])
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            backend
                .read(&[FilterSnapshot::new().id(live_future.id())])
                .unwrap(),
            vec![live_future]
        );
    }
}
