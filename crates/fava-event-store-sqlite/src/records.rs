use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use nostr::prelude::{EventId, Filter, Kind, PublicKey, RelayUrl, Signature, Tag, Tags};
use rusqlite::{Connection, limits::Limit, params, params_from_iter, types::Value};

use crate::values;

pub fn write(connection: &Connection, record: &EventRecord) -> rusqlite::Result<()> {
    let event = record.event();
    let inserted = connection
        .prepare_cached(
            "INSERT OR IGNORE INTO events (id, pubkey, created_at, kind, content, sig)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![
            event.id.as_bytes(),
            event.pubkey.as_bytes(),
            values::timestamp(event.created_at),
            event.kind.as_u16(),
            event.content,
            event.sig.as_ref().map(Signature::as_bytes)
        ])?;
    if inserted != 0 {
        let mut insert = connection.prepare_cached(
            "INSERT INTO event_tags (event_id, tag_position, field_position, value)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (tag_position, tag) in (0_i64..).zip(event.tags.iter()) {
            for (field_position, value) in (0_i64..).zip(tag.as_slice()) {
                insert.execute(params![
                    event.id.as_bytes(),
                    tag_position,
                    field_position,
                    value
                ])?;
            }
        }
    } else if let Some(signature) = event.sig {
        connection
            .prepare_cached("UPDATE events SET sig = ?2 WHERE id = ?1 AND sig IS NULL")?
            .execute(params![event.id.as_bytes(), signature.as_bytes()])?;
    }
    let mut associate = connection.prepare_cached(
        "INSERT INTO event_relays (event_id, relay, observed_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(event_id, relay) DO UPDATE SET observed_at = excluded.observed_at
         WHERE (event_relays.observed_at IS NULL AND excluded.observed_at IS NOT NULL)
            OR excluded.observed_at > event_relays.observed_at",
    )?;
    for (relay, observed) in record.relays() {
        associate.execute(params![
            event.id.as_bytes(),
            relay.as_str(),
            observed.map(values::timestamp)
        ])?;
    }
    Ok(())
}

pub fn read(connection: &Connection, filters: &[Filter]) -> rusqlite::Result<Vec<EventRecord>> {
    let maximum = usize::try_from(connection.limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER)?)
        .expect("SQLite variable limit is nonnegative");
    let mut pending = filters.to_vec();
    let mut loaded = BTreeMap::new();
    while let Some(filter) = pending.pop() {
        if filter.generic_tags.values().any(BTreeSet::is_empty) {
            continue;
        }
        let (sql, parameters) = query(&filter);
        if parameters.len() > maximum {
            let (left, right) = split(filter);
            pending.extend([left, right]);
            continue;
        }
        let mut statement = connection.prepare_cached(&sql)?;
        let mut rows = statement.query(params_from_iter(parameters.iter()))?;
        while let Some(row) = rows.next()? {
            let id = values::blob(row, 0, |bytes| Ok(EventId::from_slice(bytes)?))?;
            if let std::collections::btree_map::Entry::Vacant(entry) = loaded.entry(id) {
                entry.insert(Loaded {
                    event: event_fields(row, id)?,
                    relays: BTreeMap::new(),
                });
            }
        }
    }
    let ids: Vec<_> = loaded.keys().copied().collect();
    for chunk in ids.chunks(maximum) {
        hydrate(connection, chunk, &mut loaded)?;
    }
    Ok(loaded
        .into_values()
        .map(|Loaded { event, relays }| EventRecord::new(Arc::new(event), relays))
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

fn query(filter: &Filter) -> (String, Vec<Value>) {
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
            .map(|kind| Value::Integer(i64::from(kind.as_u16())))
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
            "id IN (SELECT v.event_id FROM event_tags v JOIN event_tags n
             ON n.event_id = v.event_id AND n.tag_position = v.tag_position
             AND n.field_position = 0
             WHERE v.field_position = 1 AND n.value = ? AND v.value IN ({}))",
            vec!["?"; values.len()].join(",")
        ));
        parameters.push(Value::Text(letter.to_string()));
        parameters.extend(values.iter().cloned().map(Value::Text));
    }
    let mut sql = "SELECT id, pubkey, created_at, kind, content, sig FROM events".to_owned();
    if !conditions.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&conditions.join(" AND "));
    }
    (sql, parameters)
}

// Distribute one alternative set over two otherwise identical filters. This preserves
// conjunctions between dimensions while keeping each statement within SQLite's own limit.
fn split(mut filter: Filter) -> (Filter, Filter) {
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
    relays: BTreeMap<RelayUrl, Option<nostr::prelude::Timestamp>>,
}

fn parse_tag(fields: Vec<String>) -> rusqlite::Result<Tag> {
    Tag::parse(fields).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn event_fields(row: &rusqlite::Row<'_>, id: EventId) -> rusqlite::Result<Event> {
    Ok(Event {
        id,
        pubkey: values::blob(row, 1, |bytes| Ok(PublicKey::from_slice(bytes)?))?,
        created_at: values::read_timestamp(row, 2)?,
        kind: Kind::from(row.get::<_, u16>(3)?),
        tags: Tags::default(),
        content: row.get(4)?,
        sig: if matches!(row.get_ref(5)?, rusqlite::types::ValueRef::Null) {
            None
        } else {
            Some(values::blob(row, 5, |bytes| {
                Ok(Signature::from_slice(bytes)?)
            })?)
        },
    })
}

fn hydrate(
    connection: &Connection,
    ids: &[EventId],
    loaded: &mut BTreeMap<EventId, Loaded>,
) -> rusqlite::Result<()> {
    let placeholders = vec!["?"; ids.len()].join(",");
    let mut statement = connection.prepare_cached(&format!(
        "SELECT event_id, tag_position, field_position, value FROM event_tags
         WHERE event_id IN ({placeholders}) ORDER BY event_id, tag_position, field_position"
    ))?;
    let mut previous = None;
    let mut fields = Vec::new();
    for field in
        statement.query_map(params_from_iter(ids.iter().map(EventId::as_bytes)), |row| {
            Ok((
                values::blob(row, 0, |bytes| Ok(EventId::from_slice(bytes)?))?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(3)?,
            ))
        })?
    {
        let (id, position, value) = field?;
        if previous != Some((id, position)) {
            if let Some((id, _)) = previous {
                loaded
                    .get_mut(&id)
                    .unwrap()
                    .event
                    .tags
                    .push(parse_tag(std::mem::take(&mut fields))?);
            }
            previous = Some((id, position));
        }
        fields.push(value);
    }
    if let Some((id, _)) = previous {
        loaded
            .get_mut(&id)
            .unwrap()
            .event
            .tags
            .push(parse_tag(fields)?);
    }
    let mut statement = connection.prepare_cached(&format!(
        "SELECT event_id, relay, observed_at FROM event_relays WHERE event_id IN ({placeholders})"
    ))?;
    for association in
        statement.query_map(params_from_iter(ids.iter().map(EventId::as_bytes)), |row| {
            let id = values::blob(row, 0, |bytes| Ok(EventId::from_slice(bytes)?))?;
            let relay: String = row.get(1)?;
            let relay = RelayUrl::parse(&relay).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    1,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?;
            Ok((id, relay, values::optional_timestamp(row, 2)?))
        })?
    {
        let (id, relay, at) = association?;
        loaded.get_mut(&id).unwrap().relays.insert(relay, at);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqliteStoreBackend;
    use fava_event_model::matches_filter;
    use fava_event_store::{CacheWrite, StoreBackend};
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, SingleLetterTag, Timestamp};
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
            && statement
                .sql()
                .starts_with("SELECT id, pubkey, created_at, kind, content, sig FROM events")
            && let Some((ready, completed)) =
                READ_HANDOFF.with(|handoff| handoff.borrow_mut().take())
        {
            ready.send(()).unwrap();
            completed
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
        }
    }

    fn event(keys: &Keys, kind: Kind, at: u64, tags: Vec<Tag>) -> EventRecord {
        EventRecord::new(
            Arc::new(
                EventBuilder::new(kind, "Unicode 🦀, quotes \" and \0")
                    .custom_created_at(Timestamp::from_secs(at))
                    .tags(tags)
                    .finalize(keys)
                    .unwrap()
                    .into(),
            ),
            Default::default(),
        )
    }

    fn ids(records: &[EventRecord]) -> BTreeSet<EventId> {
        records.iter().map(EventRecord::id).collect()
    }

    #[test]
    fn parsed_fields_tags_and_full_unsigned_times_roundtrip() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let record = event(
            &keys,
            Kind::Custom(65535),
            u64::MAX,
            vec![
                Tag::parse(["odd", "", "third", "fourth"]).unwrap(),
                Tag::parse(["t", "a", "a"]).unwrap(),
                Tag::parse(["t", "a", "a"]).unwrap(),
                Tag::parse(["alone"]).unwrap(),
                Tag::parse(["T", "Upper"]).unwrap(),
            ],
        );
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let record = EventRecord::new(
            Arc::clone(record.event()),
            [(relay, Some(Timestamp::from_secs(u64::MAX)))].into(),
        );
        backend
            .write(&CacheWrite {
                records: vec![record.clone()],
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            backend.read(&[Filter::new()]).unwrap().as_slice(),
            std::slice::from_ref(&record)
        );
        assert_eq!(
            backend
                .read(&[Filter::new().since(Timestamp::from_secs(u64::MAX))])
                .unwrap(),
            [record]
        );
        assert!(
            backend
                .read(&[Filter::new().until(Timestamp::from_secs(u64::MAX - 1))])
                .unwrap()
                .is_empty()
        );
        let connection = backend.connection.lock().unwrap();
        assert_eq!(connection.query_row("SELECT typeof(id), typeof(pubkey), typeof(created_at), typeof(sig) FROM events", [],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?, row.get::<_, String>(3)?))).unwrap(),
            ("blob".into(), "blob".into(), "blob".into(), "blob".into()));
    }

    #[test]
    fn indexed_sql_matches_model_filter_conjunctions_and_unions() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let authors: Vec<_> = (0..5).map(|_| Keys::generate()).collect();
        let records: Vec<_> = (0..80)
            .map(|index| {
                event(
                    &authors[index % 5],
                    if index % 2 == 0 {
                        Kind::TextNote
                    } else {
                        Kind::Metadata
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
            })
            .collect();
        backend
            .write(&CacheWrite {
                records: records.clone(),
                ..Default::default()
            })
            .unwrap();
        let mut empty = Filter::new();
        empty.ids = Some(BTreeSet::new());
        empty.authors = Some(BTreeSet::new());
        empty.kinds = Some(BTreeSet::new());
        let mut impossible = Filter::new();
        impossible
            .generic_tags
            .insert(SingleLetterTag::LOWERCASE_T, BTreeSet::new());
        let cases = vec![
            vec![],
            vec![Filter::new()],
            vec![empty],
            vec![impossible],
            vec![
                Filter::new().id(records[3].id()),
                Filter::new().id(records[3].id()),
            ],
            vec![
                Filter::new()
                    .authors([authors[0].public_key(), authors[2].public_key()])
                    .kind(Kind::TextNote)
                    .since(Timestamp::from_secs(10))
                    .until(Timestamp::from_secs(60))
                    .hashtags(["rust", "missing"])
                    .limit(0),
            ],
            vec![
                Filter::new().hashtag("rust"),
                Filter::new().author(authors[4].public_key()),
            ],
            vec![Filter::new().custom_tag(SingleLetterTag::LOWERCASE_X, "only-y")],
            vec![
                Filter::new()
                    .custom_tag(SingleLetterTag::LOWERCASE_X, "only-x")
                    .custom_tag(SingleLetterTag::LOWERCASE_Y, "only-y"),
            ],
            vec![Filter::new().custom_tag(SingleLetterTag::UPPERCASE_T, "Upper")],
            vec![Filter::new().custom_tag(SingleLetterTag::LOWERCASE_Z, "quote' _ ?")],
            vec![
                Filter::new()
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
                        .any(|filter| matches_filter(record.event(), filter))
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

    #[test]
    fn selective_filter_plans_use_event_and_tag_indexes() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let record = event(&keys, Kind::TextNote, 1, vec![Tag::hashtag("rust")]);
        backend
            .write(&CacheWrite {
                records: vec![record.clone()],
                ..Default::default()
            })
            .unwrap();
        let connection = backend.connection.lock().unwrap();
        for (filter, index) in [
            (Filter::new().id(record.id()), "PRIMARY KEY"),
            (
                Filter::new().author(keys.public_key()).kind(Kind::TextNote),
                "events_author_kind_time",
            ),
            (Filter::new().kind(Kind::TextNote), "events_kind_time"),
            (Filter::new().since(Timestamp::from_secs(1)), "events_time"),
            (Filter::new().hashtag("rust"), "event_tags_value"),
        ] {
            let (sql, parameters) = query(&filter);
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

    #[test]
    fn overlapping_candidate_filters_hydrate_each_complete_record_once() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let alice = Keys::generate();
        let bob = Keys::generate();
        let first = event(
            &alice,
            Kind::TextNote,
            1,
            vec![
                Tag::hashtag("rust"),
                Tag::parse(["odd", "kept", "third"]).unwrap(),
            ],
        );
        let first = EventRecord::new(
            Arc::clone(first.event()),
            [
                (
                    RelayUrl::parse("wss://one.example").unwrap(),
                    Some(Timestamp::from_secs(3)),
                ),
                (RelayUrl::parse("wss://two.example").unwrap(), None),
            ]
            .into(),
        );
        let second = event(&bob, Kind::TextNote, 2, vec![Tag::hashtag("rust")]);
        let excluded = event(&alice, Kind::Metadata, 3, vec![Tag::hashtag("other")]);
        backend
            .write(&CacheWrite {
                records: vec![first.clone(), second.clone(), excluded],
                ..Default::default()
            })
            .unwrap();
        let filters = [
            Filter::new()
                .author(alice.public_key())
                .kind(Kind::TextNote),
            Filter::new().hashtag("rust"),
            Filter::new().id(first.id()),
        ];
        backend
            .connection
            .lock()
            .unwrap()
            .trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(count_selects));
        SELECTS.with(|count| count.set(0));
        let selected = backend.read(&filters).unwrap();
        let mut expected = vec![first, second];
        expected.sort_by_key(EventRecord::id);
        assert_eq!(selected, expected);
        SELECTS.with(|count| {
            assert!(
                count.get() <= 5,
                "{} SQL reads for 3 overlapping filters",
                count.get()
            )
        });
    }

    #[test]
    fn broad_reads_hydrate_selected_events_in_sets_without_per_event_queries() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys = Keys::generate();
        let records: Vec<_> = (0..80)
            .map(|at| {
                event(
                    &keys,
                    Kind::TextNote,
                    at,
                    vec![
                        Tag::hashtag("rust"),
                        Tag::parse(["unknown", "kept", "all fields"]).unwrap(),
                    ],
                )
            })
            .collect();
        backend
            .write(&CacheWrite {
                records: records.clone(),
                ..Default::default()
            })
            .unwrap();
        backend
            .connection
            .lock()
            .unwrap()
            .trace_v2(TraceEventCodes::SQLITE_TRACE_STMT, Some(count_selects));
        SELECTS.with(|count| count.set(0));
        assert_eq!(
            ids(&backend
                .read(&[Filter::new().author(keys.public_key())])
                .unwrap()),
            ids(&records)
        );
        SELECTS.with(|count| assert!(count.get() <= 3, "{} SQL reads for 80 events", count.get()));
        SELECTS.with(|count| count.set(0));
        backend
            .write(&CacheWrite {
                records,
                ..Default::default()
            })
            .unwrap();
        SELECTS.with(|count| {
            assert_eq!(
                count.get(),
                0,
                "duplicate arrivals do not load stored history"
            )
        });
    }

    #[test]
    fn set_hydration_uses_one_snapshot_when_another_connection_commits() {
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
        backend
            .connection
            .lock()
            .unwrap()
            .execute_batch("PRAGMA journal_mode = WAL;")
            .unwrap();
        let original = event(
            &Keys::generate(),
            Kind::TextNote,
            1,
            vec![Tag::hashtag("rust")],
        );
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let original = EventRecord::new(
            Arc::clone(original.event()),
            [(relay.clone(), Some(Timestamp::from_secs(1)))].into(),
        );
        backend
            .write(&CacheWrite {
                records: vec![original.clone()],
                ..Default::default()
            })
            .unwrap();
        let writer = SqliteStoreBackend::open(&path).unwrap();
        let updated = EventRecord::new(
            Arc::clone(original.event()),
            [(relay, Some(Timestamp::from_secs(2)))].into(),
        );
        let (ready, start) = mpsc::channel();
        let (completed, done) = mpsc::channel();
        let task = std::thread::spawn(move || {
            start
                .recv_timeout(std::time::Duration::from_secs(3))
                .unwrap();
            writer
                .write(&CacheWrite {
                    records: vec![updated.clone()],
                    ..Default::default()
                })
                .unwrap();
            completed.send(()).unwrap();
            updated
        });
        READ_HANDOFF.with(|handoff| *handoff.borrow_mut() = Some((ready, done)));
        backend.connection.lock().unwrap().trace_v2(
            TraceEventCodes::SQLITE_TRACE_PROFILE,
            Some(update_associations_after_candidates),
        );
        let selected = backend.read(&[Filter::new().id(original.id())]).unwrap();
        assert_eq!(selected, [original]);
        let updated = task.join().unwrap();
        assert_eq!(
            backend.read(&[Filter::new().id(updated.id())]).unwrap(),
            [updated]
        );
        drop(backend);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn oversized_alternatives_split_without_weakening_other_conditions() {
        let backend = SqliteStoreBackend::open(":memory:").unwrap();
        let keys: Vec<_> = (0..70).map(|_| Keys::generate()).collect();
        let included = event(&keys[30], Kind::TextNote, 20, vec![Tag::hashtag("wanted")]);
        let wrong_kind = event(&keys[40], Kind::Metadata, 20, vec![Tag::hashtag("wanted")]);
        let wrong_tag = event(&keys[50], Kind::TextNote, 20, vec![Tag::hashtag("other")]);
        backend
            .write(&CacheWrite {
                records: vec![included.clone(), wrong_kind, wrong_tag],
                ..Default::default()
            })
            .unwrap();
        backend
            .connection
            .lock()
            .unwrap()
            .set_limit(Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 16)
            .unwrap();
        let by_author = Filter::new()
            .authors(keys.iter().map(Keys::public_key))
            .kind(Kind::TextNote)
            .hashtag("wanted")
            .since(Timestamp::from_secs(20));
        let mut values: Vec<_> = (0..70).map(|i| format!("not-{i}")).collect();
        values.push("wanted".into());
        let by_tag = Filter::new()
            .author(keys[30].public_key())
            .hashtags(values)
            .kind(Kind::TextNote);
        assert_eq!(backend.read(&[by_author, by_tag]).unwrap(), [included]);
    }
}
