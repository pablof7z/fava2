//! SQLite implementation of the Fava event-cache contract.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fava_event_model::{Clock, Delivery, EventRecord, SearchProvenance, Source, SystemClock};
use fava_event_store::EventStore;
use nostr::prelude::{Event, EventId, Filter, Kind, RelayUrl, Timestamp};
use rusqlite::types::Value;
use rusqlite::vtab::array::Array;
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};

const BUSY_TIMEOUT: Duration = Duration::from_millis(5_000);
const FIRST_PAGE: usize = 32;
const MAX_PAGE: usize = 1_024;
const MAX_RANGES: usize = 4_096;
const RECENT_IDS_CAPACITY: usize = 4_096;

#[cfg(test)]
std::thread_local! {
    static RANGE_ROWS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

// Prescribed by event-cache-stores design decision 7.
const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS events (id BLOB NOT NULL UNIQUE, rank INTEGER NOT NULL, author BLOB NOT NULL,
  kind INTEGER NOT NULL, expiration INTEGER, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS events_all ON events (rank, id, expiration);
CREATE INDEX IF NOT EXISTS events_by_author ON events (author, rank, id, expiration);
CREATE INDEX IF NOT EXISTS events_by_kind ON events (kind, rank, id, expiration);
CREATE INDEX IF NOT EXISTS events_by_author_kind ON events (author, kind, rank, id, expiration);
CREATE TABLE IF NOT EXISTS tags (letter TEXT NOT NULL, value TEXT NOT NULL, kind INTEGER NOT NULL,
  rank INTEGER NOT NULL, id BLOB NOT NULL, event INTEGER NOT NULL,
  PRIMARY KEY (letter, value, kind, rank, id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS tags_by_value_rank ON tags (letter, value, rank, id, event);
CREATE INDEX IF NOT EXISTS tags_by_event ON tags (event);
CREATE TABLE IF NOT EXISTS relays (source INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS sources (source INTEGER NOT NULL, rank INTEGER NOT NULL, id BLOB NOT NULL,
  event INTEGER NOT NULL, PRIMARY KEY (source, rank, id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS sources_by_event ON sources (event, source);
CREATE TABLE IF NOT EXISTS searches (relay INTEGER NOT NULL, text TEXT NOT NULL, rank INTEGER NOT NULL,
  id BLOB NOT NULL, event INTEGER NOT NULL, PRIMARY KEY (relay, text, rank, id)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS searches_by_event ON searches (event, relay, text);
CREATE TABLE IF NOT EXISTS winners (kind INTEGER NOT NULL, author BLOB NOT NULL, identifier TEXT NOT NULL,
  rank INTEGER NOT NULL, id BLOB NOT NULL, PRIMARY KEY (kind, author, identifier)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deletions (id BLOB NOT NULL, author BLOB NOT NULL, PRIMARY KEY (id, author)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deleted_until (kind INTEGER NOT NULL, author BLOB NOT NULL, identifier TEXT NOT NULL,
  until INTEGER NOT NULL, PRIMARY KEY (kind, author, identifier)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS expirations (expiration INTEGER NOT NULL, event INTEGER NOT NULL,
  PRIMARY KEY (expiration, event)) WITHOUT ROWID;
"#;

const REQUIRED_OBJECTS: &[&str] = &[
    "events",
    "events_all",
    "events_by_author",
    "events_by_kind",
    "events_by_author_kind",
    "tags",
    "tags_by_value_rank",
    "tags_by_event",
    "relays",
    "sources",
    "sources_by_event",
    "searches",
    "searches_by_event",
    "winners",
    "deletions",
    "deleted_until",
    "expirations",
];

/// Failure returned by [`SqliteEventStore`].
#[derive(Debug)]
pub enum SqliteEventStoreError {
    /// SQLite rejected an operation.
    Sqlite(rusqlite::Error),
    /// A stored event was not valid JSON.
    Json(serde_json::Error),
    /// The path is not an initialized Fava SQLite event cache.
    InvalidDatabase(String),
    /// An internal connection lock was poisoned.
    LockPoisoned,
}

impl fmt::Display for SqliteEventStoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(error) => write!(formatter, "SQLite event store: {error}"),
            Self::Json(error) => write!(formatter, "invalid stored event JSON: {error}"),
            Self::InvalidDatabase(reason) => {
                write!(formatter, "invalid SQLite event store: {reason}")
            }
            Self::LockPoisoned => formatter.write_str("SQLite event store lock poisoned"),
        }
    }
}

impl std::error::Error for SqliteEventStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sqlite(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::InvalidDatabase(_) | Self::LockPoisoned => None,
        }
    }
}

impl From<rusqlite::Error> for SqliteEventStoreError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sqlite(error)
    }
}

impl From<serde_json::Error> for SqliteEventStoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// SQLite-backed event cache using one writer and pooled read connections.
#[derive(Clone)]
pub struct SqliteEventStore<C: Clock = SystemClock> {
    inner: Arc<Inner<C>>,
}

struct Inner<C> {
    path: PathBuf,
    clock: C,
    writer: Mutex<Connection>,
    recent_ids: Mutex<RecentIds>,
    readers: Mutex<Vec<Connection>>,
}

#[derive(Default)]
struct RecentIds {
    entries: BTreeMap<EventId, Option<Timestamp>>,
    order: VecDeque<EventId>,
}

impl RecentIds {
    fn get(&mut self, id: &EventId) -> Option<Option<Timestamp>> {
        let expiration = self.entries.get(id).copied()?;
        self.touch(*id);
        Some(expiration)
    }

    fn insert(&mut self, id: EventId, expiration: Option<Timestamp>) {
        self.entries.insert(id, expiration);
        self.touch(id);
        while self.entries.len() > RECENT_IDS_CAPACITY {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
    }

    fn remove(&mut self, id: &EventId) {
        self.entries.remove(id);
        self.order.retain(|candidate| candidate != id);
    }

    fn remove_bytes(&mut self, id: &[u8]) {
        if let Some(id) = self
            .entries
            .keys()
            .find(|candidate| candidate.as_bytes().as_slice() == id)
            .copied()
        {
            self.remove(&id);
        }
    }

    fn touch(&mut self, id: EventId) {
        self.order.retain(|candidate| *candidate != id);
        self.order.push_back(id);
    }
}

enum RecentIdUpdate {
    Held(EventId, Option<Timestamp>),
    Removed(Vec<u8>),
}

impl<C: Clock> SqliteEventStore<C> {
    /// Creates or initializes an event-cache database at `path`.
    pub fn create(path: impl AsRef<Path>, clock: C) -> Result<Self, SqliteEventStoreError> {
        let path = path.as_ref().to_path_buf();
        let connection = Connection::open(&path)?;
        configure_connection(&connection, false)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.execute_batch(SCHEMA)?;
        Ok(Self::from_connection(path, clock, connection))
    }

    /// Opens an existing, complete WAL event-cache database without migrating it.
    pub fn open(path: impl AsRef<Path>, clock: C) -> Result<Self, SqliteEventStoreError> {
        let path = path.as_ref().to_path_buf();
        if !path.is_file() {
            return Err(SqliteEventStoreError::InvalidDatabase(
                "database file does not exist".to_owned(),
            ));
        }

        // Validate through a read-only handle so rejected inputs remain untouched.
        let validation = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        validation.busy_timeout(BUSY_TIMEOUT)?;
        let journal_mode: String =
            validation.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            return Err(SqliteEventStoreError::InvalidDatabase(
                "journal_mode is not WAL".to_owned(),
            ));
        }
        for name in REQUIRED_OBJECTS {
            let present: bool = validation.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = ?1)",
                [name],
                |row| row.get(0),
            )?;
            if !present {
                return Err(SqliteEventStoreError::InvalidDatabase(format!(
                    "required schema object {name} is missing"
                )));
            }
        }
        drop(validation);

        let connection = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        configure_connection(&connection, false)?;
        Ok(Self::from_connection(path, clock, connection))
    }

    fn from_connection(path: PathBuf, clock: C, connection: Connection) -> Self {
        Self {
            inner: Arc::new(Inner {
                path,
                clock,
                writer: Mutex::new(connection),
                recent_ids: Mutex::new(RecentIds::default()),
                readers: Mutex::new(Vec::new()),
            }),
        }
    }

    fn with_reader<T>(
        &self,
        read: impl FnOnce(&Transaction<'_>) -> Result<T, SqliteEventStoreError>,
    ) -> Result<T, SqliteEventStoreError> {
        let mut connection = self
            .inner
            .readers
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?
            .pop()
            .map(Ok)
            .unwrap_or_else(|| open_reader(&self.inner.path))?;
        let result = {
            let transaction = connection.transaction()?;
            let result = read(&transaction);
            match result {
                Ok(value) => {
                    transaction.commit()?;
                    Ok(value)
                }
                Err(error) => Err(error),
            }
        };
        self.inner
            .readers
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?
            .push(connection);
        result
    }
}

fn configure_connection(
    connection: &Connection,
    query_only: bool,
) -> Result<(), SqliteEventStoreError> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "synchronous", "NORMAL")?;
    rusqlite::vtab::array::load_module(connection)?;
    if query_only {
        connection.pragma_update(None, "query_only", true)?;
    }
    Ok(())
}

fn open_reader(path: &Path) -> Result<Connection, SqliteEventStoreError> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    configure_connection(&connection, true)?;
    Ok(connection)
}

/// Maps unsigned values into signed SQLite integers without changing their order.
fn ordered(value: u64) -> i64 {
    (value ^ (1 << 63)) as i64
}

fn rank(created_at: Timestamp) -> i64 {
    ordered(!created_at.as_secs())
}

fn delete_event(
    transaction: &Transaction<'_>,
    rowid: i64,
    updates: &mut Vec<RecentIdUpdate>,
) -> rusqlite::Result<()> {
    let id = transaction.query_row("SELECT id FROM events WHERE rowid = ?1", [rowid], |row| {
        row.get::<_, Vec<u8>>(0)
    })?;
    transaction.execute("DELETE FROM tags WHERE event = ?1", [rowid])?;
    transaction.execute("DELETE FROM sources WHERE event = ?1", [rowid])?;
    transaction.execute("DELETE FROM searches WHERE event = ?1", [rowid])?;
    transaction.execute("DELETE FROM expirations WHERE event = ?1", [rowid])?;
    transaction.execute("DELETE FROM events WHERE rowid = ?1", [rowid])?;
    updates.push(RecentIdUpdate::Removed(id));
    Ok(())
}

fn delete_event_by_id_author(
    transaction: &Transaction<'_>,
    id: &[u8],
    author: &[u8],
    updates: &mut Vec<RecentIdUpdate>,
) -> rusqlite::Result<()> {
    let rowid = transaction
        .query_row(
            "SELECT rowid FROM events WHERE id = ?1 AND author = ?2",
            params![id, author],
            |row| row.get::<_, i64>(0),
        )
        .optional()?;
    if let Some(rowid) = rowid {
        delete_event(transaction, rowid, updates)?;
    }
    Ok(())
}

fn delete_expired(
    transaction: &Transaction<'_>,
    now: Timestamp,
    updates: &mut Vec<RecentIdUpdate>,
) -> rusqlite::Result<()> {
    let rowids = {
        let mut statement = transaction.prepare(
            "SELECT event FROM expirations WHERE expiration < ?1 ORDER BY expiration, event",
        )?;
        statement
            .query_map([ordered(now.as_secs())], |row| row.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?
    };
    for rowid in rowids {
        delete_event(transaction, rowid, updates)?;
    }
    Ok(())
}

fn source_id(transaction: &Transaction<'_>, source: &Source) -> rusqlite::Result<i64> {
    match source {
        Source::Local => Ok(0),
        Source::Relay(url) => {
            let url = url.to_string();
            transaction.execute(
                "INSERT INTO relays (source, url) \
                 VALUES ((SELECT COALESCE(MAX(source), 0) + 1 FROM relays), ?1) \
                 ON CONFLICT(url) DO NOTHING",
                [&url],
            )?;
            transaction.query_row("SELECT source FROM relays WHERE url = ?1", [&url], |row| {
                row.get(0)
            })
        }
    }
}

fn save_delivery(
    transaction: &Transaction<'_>,
    delivery: &Delivery,
    now: Timestamp,
    updates: &mut Vec<RecentIdUpdate>,
) -> Result<(), SqliteEventStoreError> {
    let event = delivery.event.as_ref();
    if event.kind.is_ephemeral() {
        return Ok(());
    }
    let event_rank = rank(event.created_at);
    let event_id = event.id.as_bytes().as_slice();
    let author = event.pubkey.as_bytes().as_slice();

    if let Some(rowid) = transaction
        .query_row(
            "SELECT rowid FROM events WHERE id = ?1",
            [event_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
    {
        let source = source_id(transaction, &delivery.source)?;
        transaction.execute(
            "INSERT OR IGNORE INTO sources (source, rank, id, event) VALUES (?1, ?2, ?3, ?4)",
            params![source, event_rank, event_id, rowid],
        )?;
        save_searches(transaction, delivery, event_rank, event_id, rowid)?;
        updates.push(RecentIdUpdate::Held(event.id, event.tags.expiration()));
        return Ok(());
    }

    let mut keep = true;
    if let Some(coordinate) = event.coordinate() {
        let old: Option<(i64, Vec<u8>)> = transaction
            .query_row(
                "SELECT rank, id FROM winners WHERE kind = ?1 AND author = ?2 AND identifier = ?3",
                params![
                    i64::from(coordinate.kind.as_u16()),
                    coordinate.public_key.as_bytes().as_slice(),
                    coordinate.identifier
                ],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let changed = transaction.execute(
            "INSERT INTO winners (kind, author, identifier, rank, id) VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT DO UPDATE SET rank = excluded.rank, id = excluded.id \
             WHERE (excluded.rank, excluded.id) < (winners.rank, winners.id)",
            params![
                i64::from(coordinate.kind.as_u16()),
                coordinate.public_key.as_bytes().as_slice(),
                coordinate.identifier,
                event_rank,
                event_id
            ],
        )?;
        if changed == 0 {
            keep = false;
        } else if let Some((_, old_id)) = old
            && old_id.as_slice() != event_id
            && let Some(rowid) = transaction
                .query_row("SELECT rowid FROM events WHERE id = ?1", [&old_id], |row| {
                    row.get(0)
                })
                .optional()?
        {
            delete_event(transaction, rowid, updates)?;
        }
    }

    if event.kind == Kind::EventDeletion {
        for target in event.tags.event_ids() {
            transaction.execute(
                "INSERT OR IGNORE INTO deletions (id, author) VALUES (?1, ?2)",
                params![target.as_bytes().as_slice(), author],
            )?;
            delete_event_by_id_author(transaction, target.as_bytes(), author, updates)?;
        }
        for coordinate in event
            .tags
            .coordinates()
            .filter(|coordinate| coordinate.public_key == event.pubkey)
        {
            let deletion_time = ordered(event.created_at.as_secs());
            transaction.execute(
                "INSERT INTO deleted_until (kind, author, identifier, until) VALUES (?1, ?2, ?3, ?4) \
                 ON CONFLICT DO UPDATE SET until = excluded.until WHERE excluded.until > deleted_until.until",
                params![
                    i64::from(coordinate.kind.as_u16()), author,
                    coordinate.identifier, deletion_time
                ],
            )?;
            let target: Option<(Vec<u8>, i64)> = transaction
                .query_row(
                    "SELECT id, rank FROM winners WHERE kind = ?1 AND author = ?2 AND identifier = ?3",
                    params![i64::from(coordinate.kind.as_u16()), author, coordinate.identifier],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            if let Some((target_id, target_rank)) = target
                && target_rank >= rank(event.created_at)
                && let Some(rowid) = transaction
                    .query_row(
                        "SELECT rowid FROM events WHERE id = ?1",
                        [&target_id],
                        |row| row.get(0),
                    )
                    .optional()?
            {
                delete_event(transaction, rowid, updates)?;
            }
        }
    }

    if event.is_expired_at(now) {
        keep = false;
    }
    if transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM deletions WHERE id = ?1 AND author = ?2)",
        params![event_id, author],
        |row| row.get::<_, bool>(0),
    )? {
        keep = false;
    }
    if let Some(coordinate) = event.coordinate() {
        let deleted_until: Option<i64> = transaction
            .query_row(
                "SELECT until FROM deleted_until WHERE kind = ?1 AND author = ?2 AND identifier = ?3",
                params![
                    i64::from(coordinate.kind.as_u16()),
                    coordinate.public_key.as_bytes().as_slice(),
                    coordinate.identifier
                ],
                |row| row.get(0),
            )
            .optional()?;
        if deleted_until.is_some_and(|until| ordered(event.created_at.as_secs()) <= until) {
            keep = false;
        }
    }
    if !keep {
        updates.push(RecentIdUpdate::Removed(event_id.to_vec()));
        return Ok(());
    }

    let expiration = event
        .tags
        .expiration()
        .map(|value| ordered(value.as_secs()));
    let json = serde_json::to_string(event)?;
    let rowid: i64 = transaction.query_row(
        "INSERT INTO events (id, rank, author, kind, expiration, json) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING rowid",
        params![
            event_id,
            event_rank,
            author,
            i64::from(event.kind.as_u16()),
            expiration,
            json
        ],
        |row| row.get(0),
    )?;
    for tag in event.tags.iter() {
        if let (Some(letter), Some(value)) = (tag.single_letter_tag(), tag.content()) {
            transaction.execute(
                "INSERT OR IGNORE INTO tags (letter, value, kind, rank, id, event) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    letter.as_str(),
                    value,
                    i64::from(event.kind.as_u16()),
                    event_rank,
                    event_id,
                    rowid
                ],
            )?;
        }
    }
    let source = source_id(transaction, &delivery.source)?;
    transaction.execute(
        "INSERT INTO sources (source, rank, id, event) VALUES (?1, ?2, ?3, ?4)",
        params![source, event_rank, event_id, rowid],
    )?;
    save_searches(transaction, delivery, event_rank, event_id, rowid)?;
    if let Some(expiration) = expiration {
        transaction.execute(
            "INSERT INTO expirations (expiration, event) VALUES (?1, ?2)",
            params![expiration, rowid],
        )?;
    }
    updates.push(RecentIdUpdate::Held(event.id, event.tags.expiration()));
    Ok(())
}

fn save_searches(
    transaction: &Transaction<'_>,
    delivery: &Delivery,
    event_rank: i64,
    event_id: &[u8],
    rowid: i64,
) -> Result<(), SqliteEventStoreError> {
    for search in &delivery.searches {
        if !matches!(&delivery.source, Source::Relay(relay) if relay == search.relay()) {
            continue;
        }
        let relay = source_id(transaction, &Source::Relay(search.relay().clone()))?;
        transaction.execute(
            "INSERT OR IGNORE INTO searches (relay, text, rank, id, event) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![relay, search.text(), event_rank, event_id, rowid],
        )?;
    }
    Ok(())
}

impl<C: Clock> EventStore for SqliteEventStore<C> {
    type Error = SqliteEventStoreError;

    fn has_event_id(&self, id: &EventId) -> Result<bool, Self::Error> {
        let now = self.inner.clock.now();
        let connection = self
            .inner
            .writer
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?;
        let mut recent = self
            .inner
            .recent_ids
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?;
        if let Some(expiration) = recent.get(id) {
            if expiration.is_none_or(|expiration| expiration >= now) {
                return Ok(true);
            }
            recent.remove(id);
            return Ok(false);
        }

        let expiration = connection
            .query_row(
                "SELECT expiration FROM events WHERE id = ?1",
                [id.as_bytes().as_slice()],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()?;
        let expiration = expiration.map(|expiration| {
            expiration.map(|expiration| Timestamp::from_secs((expiration as u64) ^ (1 << 63)))
        });
        match expiration {
            Some(expiration) if expiration.is_none_or(|expiration| expiration >= now) => {
                recent.insert(*id, expiration);
                Ok(true)
            }
            Some(_) | None => Ok(false),
        }
    }

    fn save(&self, deliveries: &[Delivery]) -> Result<(), Self::Error> {
        let now = self.inner.clock.now();
        let mut connection = self
            .inner
            .writer
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?;
        let mut recent = self
            .inner
            .recent_ids
            .lock()
            .map_err(|_| SqliteEventStoreError::LockPoisoned)?;
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut updates = Vec::new();
        delete_expired(&transaction, now, &mut updates)?;
        for delivery in deliveries {
            save_delivery(&transaction, delivery, now, &mut updates)?;
        }
        transaction.commit()?;
        for update in updates {
            match update {
                RecentIdUpdate::Held(id, expiration) => recent.insert(id, expiration),
                RecentIdUpdate::Removed(id) => recent.remove_bytes(&id),
            }
        }
        Ok(())
    }

    fn query(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<Vec<EventRecord>, Self::Error> {
        let now = self.inner.clock.now();
        self.with_reader(|transaction| query_records(transaction, filters, sources, now))
    }

    fn count(
        &self,
        filters: &[Filter],
        sources: Option<&BTreeSet<Source>>,
    ) -> Result<u64, Self::Error> {
        let now = self.inner.clock.now();
        self.with_reader(|transaction| {
            Ok(query_records_ignoring_limits(transaction, filters, sources, now)?.len() as u64)
        })
    }

    fn query_search(&self, provenance: &SearchProvenance) -> Result<Vec<EventRecord>, Self::Error> {
        let now = self.inner.clock.now();
        self.with_reader(|transaction| query_search(transaction, provenance, now))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Candidate {
    rowid: i64,
    rank: i64,
    id: Vec<u8>,
    expiration: Option<i64>,
}

impl Candidate {
    fn key(&self) -> (i64, &[u8]) {
        (self.rank, &self.id)
    }
}

#[derive(Clone)]
enum Driver {
    Ids(Array),
    Tag(String, String, Option<i64>),
    AuthorKind(Vec<u8>, i64),
    Author(Vec<u8>),
    Source(i64),
    Kind(i64),
    All,
}

struct RangeCursor {
    driver: Driver,
    low: i64,
    high: i64,
    after: Option<(i64, Vec<u8>)>,
    page_size: usize,
    buffered: VecDeque<Candidate>,
    done: bool,
}

impl RangeCursor {
    fn new(driver: Driver, low: i64, high: i64) -> Self {
        Self {
            driver,
            low,
            high,
            after: None,
            page_size: FIRST_PAGE,
            buffered: VecDeque::new(),
            done: false,
        }
    }

    fn fill(
        &mut self,
        transaction: &Transaction<'_>,
        maximum_rows: Option<usize>,
    ) -> Result<(), SqliteEventStoreError> {
        if self.done || !self.buffered.is_empty() {
            return Ok(());
        }
        let requested = maximum_rows
            .map(|maximum| self.page_size.min(maximum))
            .unwrap_or(self.page_size);
        let page = fetch_page(
            transaction,
            &self.driver,
            self.low,
            self.high,
            self.after.as_ref().map(|(rank, id)| (*rank, id.as_slice())),
            requested,
        )?;
        if page.len() < requested || matches!(self.driver, Driver::Ids(_)) {
            self.done = true;
        }
        if let Some(last) = page.last() {
            self.after = Some((last.rank, last.id.clone()));
        }
        self.page_size = (self.page_size * 2).min(MAX_PAGE);
        self.buffered = page.into();
        Ok(())
    }
}

fn rows_to_candidates(mut rows: rusqlite::Rows<'_>) -> rusqlite::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    while let Some(row) = rows.next()? {
        #[cfg(test)]
        RANGE_ROWS_READ.set(RANGE_ROWS_READ.get() + 1);
        candidates.push(Candidate {
            rowid: row.get(0)?,
            rank: row.get(1)?,
            id: row.get(2)?,
            expiration: row.get(3)?,
        });
    }
    Ok(candidates)
}

fn fetch_page(
    transaction: &Transaction<'_>,
    driver: &Driver,
    low: i64,
    high: i64,
    after: Option<(i64, &[u8])>,
    limit: usize,
) -> Result<Vec<Candidate>, SqliteEventStoreError> {
    let limit = limit as i64;
    let mut candidates = match driver {
        Driver::Ids(ids) => {
            let mut statement = transaction.prepare(
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY sqlite_autoindex_events_1 \
                 WHERE id IN rarray(?1) AND rank >= ?2 AND rank <= ?3",
            )?;
            rows_to_candidates(statement.query(params![ids, low, high])?)?
        }
        Driver::Tag(letter, value, Some(kind)) => {
            let sql = if after.is_some() {
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY sqlite_autoindex_tags_1 \
                 JOIN events AS e ON e.rowid = t.event WHERE t.letter = ?1 AND t.value = ?2 AND t.kind = ?3 \
                 AND (t.rank, t.id) > (?4, ?5) AND t.rank <= ?6 ORDER BY t.rank, t.id LIMIT ?7"
            } else {
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY sqlite_autoindex_tags_1 \
                 JOIN events AS e ON e.rowid = t.event WHERE t.letter = ?1 AND t.value = ?2 AND t.kind = ?3 \
                 AND t.rank >= ?4 AND t.rank <= ?5 ORDER BY t.rank, t.id LIMIT ?6"
            };
            let mut statement = transaction.prepare(sql)?;
            if let Some((rank, id)) = after {
                rows_to_candidates(
                    statement.query(params![letter, value, kind, rank, id, high, limit])?,
                )?
            } else {
                rows_to_candidates(
                    statement.query(params![letter, value, kind, low, high, limit])?,
                )?
            }
        }
        Driver::Tag(letter, value, None) => {
            let sql = if after.is_some() {
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY tags_by_value_rank \
                 JOIN events AS e ON e.rowid = t.event WHERE t.letter = ?1 AND t.value = ?2 \
                 AND (t.rank, t.id) > (?3, ?4) AND t.rank <= ?5 ORDER BY t.rank, t.id LIMIT ?6"
            } else {
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY tags_by_value_rank \
                 JOIN events AS e ON e.rowid = t.event WHERE t.letter = ?1 AND t.value = ?2 \
                 AND t.rank >= ?3 AND t.rank <= ?4 ORDER BY t.rank, t.id LIMIT ?5"
            };
            let mut statement = transaction.prepare(sql)?;
            if let Some((rank, id)) = after {
                rows_to_candidates(statement.query(params![letter, value, rank, id, high, limit])?)?
            } else {
                rows_to_candidates(statement.query(params![letter, value, low, high, limit])?)?
            }
        }
        Driver::AuthorKind(author, kind) => {
            fetch_author_kind_page(transaction, author, *kind, low, high, after, limit)?
        }
        Driver::Author(author) => fetch_author_page(transaction, author, low, high, after, limit)?,
        Driver::Kind(kind) => fetch_kind_page(transaction, *kind, low, high, after, limit)?,
        Driver::Source(source) => {
            let sql = if after.is_some() {
                "SELECT s.event, s.rank, s.id, e.expiration FROM sources AS s INDEXED BY sqlite_autoindex_sources_1 \
                 JOIN events AS e ON e.rowid = s.event WHERE s.source = ?1 \
                 AND (s.rank, s.id) > (?2, ?3) AND s.rank <= ?4 ORDER BY s.rank, s.id LIMIT ?5"
            } else {
                "SELECT s.event, s.rank, s.id, e.expiration FROM sources AS s INDEXED BY sqlite_autoindex_sources_1 \
                 JOIN events AS e ON e.rowid = s.event WHERE s.source = ?1 \
                 AND s.rank >= ?2 AND s.rank <= ?3 ORDER BY s.rank, s.id LIMIT ?4"
            };
            let mut statement = transaction.prepare(sql)?;
            if let Some((rank, id)) = after {
                rows_to_candidates(statement.query(params![source, rank, id, high, limit])?)?
            } else {
                rows_to_candidates(statement.query(params![source, low, high, limit])?)?
            }
        }
        Driver::All => fetch_all_page(transaction, low, high, after, limit)?,
    };
    candidates.sort_by(|left, right| left.key().cmp(&right.key()));
    Ok(candidates)
}

fn fetch_author_page(
    transaction: &Transaction<'_>,
    author: &[u8],
    low: i64,
    high: i64,
    after: Option<(i64, &[u8])>,
    limit: i64,
) -> rusqlite::Result<Vec<Candidate>> {
    let sql = if after.is_some() {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author WHERE author = ?1 \
         AND (rank, id) > (?2, ?3) AND rank <= ?4 ORDER BY rank, id LIMIT ?5"
    } else {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author WHERE author = ?1 \
         AND rank >= ?2 AND rank <= ?3 ORDER BY rank, id LIMIT ?4"
    };
    let mut statement = transaction.prepare(sql)?;
    if let Some((rank, id)) = after {
        rows_to_candidates(statement.query(params![author, rank, id, high, limit])?)
    } else {
        rows_to_candidates(statement.query(params![author, low, high, limit])?)
    }
}

fn fetch_author_kind_page(
    transaction: &Transaction<'_>,
    author: &[u8],
    kind: i64,
    low: i64,
    high: i64,
    after: Option<(i64, &[u8])>,
    limit: i64,
) -> rusqlite::Result<Vec<Candidate>> {
    let sql = if after.is_some() {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author_kind \
         WHERE author = ?1 AND kind = ?2 AND (rank, id) > (?3, ?4) AND rank <= ?5 \
         ORDER BY rank, id LIMIT ?6"
    } else {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author_kind \
         WHERE author = ?1 AND kind = ?2 AND rank >= ?3 AND rank <= ?4 \
         ORDER BY rank, id LIMIT ?5"
    };
    let mut statement = transaction.prepare(sql)?;
    if let Some((rank, id)) = after {
        rows_to_candidates(statement.query(params![author, kind, rank, id, high, limit])?)
    } else {
        rows_to_candidates(statement.query(params![author, kind, low, high, limit])?)
    }
}

fn fetch_kind_page(
    transaction: &Transaction<'_>,
    kind: i64,
    low: i64,
    high: i64,
    after: Option<(i64, &[u8])>,
    limit: i64,
) -> rusqlite::Result<Vec<Candidate>> {
    let sql = if after.is_some() {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_kind WHERE kind = ?1 \
         AND (rank, id) > (?2, ?3) AND rank <= ?4 ORDER BY rank, id LIMIT ?5"
    } else {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_kind WHERE kind = ?1 \
         AND rank >= ?2 AND rank <= ?3 ORDER BY rank, id LIMIT ?4"
    };
    let mut statement = transaction.prepare(sql)?;
    if let Some((rank, id)) = after {
        rows_to_candidates(statement.query(params![kind, rank, id, high, limit])?)
    } else {
        rows_to_candidates(statement.query(params![kind, low, high, limit])?)
    }
}

fn fetch_all_page(
    transaction: &Transaction<'_>,
    low: i64,
    high: i64,
    after: Option<(i64, &[u8])>,
    limit: i64,
) -> rusqlite::Result<Vec<Candidate>> {
    let sql = if after.is_some() {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_all \
         WHERE (rank, id) > (?1, ?2) AND rank <= ?3 ORDER BY rank, id LIMIT ?4"
    } else {
        "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_all \
         WHERE rank >= ?1 AND rank <= ?2 ORDER BY rank, id LIMIT ?3"
    };
    let mut statement = transaction.prepare(sql)?;
    if let Some((rank, id)) = after {
        rows_to_candidates(statement.query(params![rank, id, high, limit])?)
    } else {
        rows_to_candidates(statement.query(params![low, high, limit])?)
    }
}

fn source_ids(
    transaction: &Transaction<'_>,
    sources: Option<&BTreeSet<Source>>,
) -> Result<Option<BTreeSet<i64>>, SqliteEventStoreError> {
    sources
        .map(|sources| {
            let mut ids = BTreeSet::new();
            for source in sources {
                match source {
                    Source::Local => {
                        ids.insert(0);
                    }
                    Source::Relay(url) => {
                        if let Some(id) = transaction
                            .query_row(
                                "SELECT source FROM relays WHERE url = ?1",
                                [url.to_string()],
                                |row| row.get(0),
                            )
                            .optional()?
                        {
                            ids.insert(id);
                        }
                    }
                }
            }
            Ok(ids)
        })
        .transpose()
}

fn tag_drivers(
    letter: &str,
    values: &BTreeSet<String>,
    kinds: Option<&BTreeSet<Kind>>,
) -> Option<Vec<Driver>> {
    let range_count = values.len().saturating_mul(kinds.map_or(1, BTreeSet::len));
    if range_count > MAX_RANGES {
        return None;
    }

    let mut drivers = Vec::with_capacity(range_count);
    for value in values {
        if let Some(kinds) = kinds {
            for kind in kinds {
                drivers.push(Driver::Tag(
                    letter.to_owned(),
                    value.clone(),
                    Some(i64::from(kind.as_u16())),
                ));
            }
        } else {
            drivers.push(Driver::Tag(letter.to_owned(), value.clone(), None));
        }
    }
    Some(drivers)
}

fn choose_drivers(filter: &Filter, sources: Option<&BTreeSet<i64>>) -> Vec<Driver> {
    if let Some(ids) = filter.ids.as_ref().filter(|ids| !ids.is_empty()) {
        let values = ids
            .iter()
            .map(|id| Value::Blob(id.as_bytes().to_vec()))
            .collect();
        return vec![Driver::Ids(Rc::new(values))];
    }

    let special = filter
        .generic_tags
        .iter()
        .filter(|(letter, values)| "epaq".contains(letter.as_char()) && !values.is_empty())
        .min_by_key(|(_, values)| values.len());
    let authors = filter.authors.as_ref().filter(|values| !values.is_empty());
    let kinds = filter.kinds.as_ref().filter(|values| !values.is_empty());
    if let Some((letter, values)) = special
        && let Some(drivers) = tag_drivers(letter.as_str(), values, kinds)
    {
        return drivers;
    }
    if let (Some(authors), Some(kinds)) = (authors, kinds)
        && authors.len().saturating_mul(kinds.len()) <= MAX_RANGES
    {
        return authors
            .iter()
            .flat_map(|author| {
                kinds.iter().map(move |kind| {
                    Driver::AuthorKind(author.as_bytes().to_vec(), i64::from(kind.as_u16()))
                })
            })
            .collect();
    }
    if let Some(authors) = authors.filter(|values| values.len() <= MAX_RANGES) {
        return authors
            .iter()
            .map(|author| Driver::Author(author.as_bytes().to_vec()))
            .collect();
    }
    if let Some(sources) = sources.filter(|values| !values.is_empty() && values.len() <= MAX_RANGES)
    {
        return sources.iter().copied().map(Driver::Source).collect();
    }
    if let Some((letter, values)) = filter
        .generic_tags
        .iter()
        .filter(|(_, values)| !values.is_empty())
        .min_by_key(|(_, values)| values.len())
        && let Some(drivers) = tag_drivers(letter.as_str(), values, kinds)
    {
        return drivers;
    }
    if let Some(kinds) = kinds.filter(|values| values.len() <= MAX_RANGES) {
        return kinds
            .iter()
            .map(|kind| Driver::Kind(i64::from(kind.as_u16())))
            .collect();
    }
    vec![Driver::All]
}

fn filter_has_empty_tag(filter: &Filter) -> bool {
    filter.generic_tags.values().any(BTreeSet::is_empty)
}

fn query_records(
    transaction: &Transaction<'_>,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
    now: Timestamp,
) -> Result<Vec<EventRecord>, SqliteEventStoreError> {
    query_records_impl(transaction, filters, sources, now, false)
}

fn query_search(
    transaction: &Transaction<'_>,
    provenance: &SearchProvenance,
    now: Timestamp,
) -> Result<Vec<EventRecord>, SqliteEventStoreError> {
    let mut statement = transaction.prepare(
        "SELECT s.event, e.json FROM searches AS s \
         JOIN relays AS r ON r.source = s.relay \
         JOIN events AS e ON e.rowid = s.event \
         WHERE r.url = ?1 AND s.text = ?2 \
         AND (e.expiration IS NULL OR e.expiration >= ?3) \
         ORDER BY s.rank, s.id",
    )?;
    let rows = statement
        .query_map(
            params![
                provenance.relay().to_string(),
                provenance.text(),
                ordered(now.as_secs())
            ],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(rowid, json)| {
            let event = serde_json::from_str(&json)?;
            let (sources, searches) = read_metadata(transaction, rowid)?;
            Ok(EventRecord::with_searches(
                Arc::new(event),
                sources,
                searches,
            ))
        })
        .collect()
}

fn query_records_ignoring_limits(
    transaction: &Transaction<'_>,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
    now: Timestamp,
) -> Result<Vec<EventRecord>, SqliteEventStoreError> {
    query_records_impl(transaction, filters, sources, now, true)
}

fn query_records_impl(
    transaction: &Transaction<'_>,
    filters: &[Filter],
    sources: Option<&BTreeSet<Source>>,
    now: Timestamp,
    ignore_limits: bool,
) -> Result<Vec<EventRecord>, SqliteEventStoreError> {
    let requested_source_ids = source_ids(transaction, sources)?;
    if requested_source_ids
        .as_ref()
        .is_some_and(BTreeSet::is_empty)
    {
        return Ok(Vec::new());
    }
    let mut union = BTreeMap::<EventId, EventRecord>::new();
    for filter in filters {
        if filter_has_empty_tag(filter) || (!ignore_limits && filter.limit == Some(0)) {
            continue;
        }
        let low = filter.until.map(rank).unwrap_or(i64::MIN);
        let high = filter.since.map(rank).unwrap_or(i64::MAX);
        if low > high {
            continue;
        }
        let mut cursors: Vec<_> = choose_drivers(filter, requested_source_ids.as_ref())
            .into_iter()
            .map(|driver| RangeCursor::new(driver, low, high))
            .collect();
        let kind_values: Option<Array> = filter
            .kinds
            .as_ref()
            .filter(|kinds| !kinds.is_empty())
            .map(|kinds| {
                Rc::new(
                    kinds
                        .iter()
                        .map(|kind| Value::Integer(i64::from(kind.as_u16())))
                        .collect::<Vec<Value>>(),
                )
            });
        let mut seen = BTreeSet::<Vec<u8>>::new();
        let limit = if ignore_limits { None } else { filter.limit };
        let mut matched = 0usize;

        loop {
            let maximum_rows = limit.map(|limit| limit.saturating_sub(matched).saturating_add(1));
            for cursor in &mut cursors {
                cursor.fill(transaction, maximum_rows)?;
            }
            let next = cursors
                .iter()
                .filter_map(|cursor| cursor.buffered.front())
                .min_by(|left, right| left.key().cmp(&right.key()))
                .cloned();
            let Some(candidate) = next else { break };
            for cursor in &mut cursors {
                if cursor
                    .buffered
                    .front()
                    .is_some_and(|front| front.key() == candidate.key())
                {
                    cursor.buffered.pop_front();
                }
            }
            if !seen.insert(candidate.id.clone())
                || candidate
                    .expiration
                    .is_some_and(|expiration| expiration < ordered(now.as_secs()))
            {
                continue;
            }

            let json: Option<String> = if let Some(kinds) = &kind_values {
                transaction
                    .query_row(
                        "SELECT json FROM events WHERE rowid = ?1 AND kind IN rarray(?2)",
                        params![candidate.rowid, kinds],
                        |row| row.get(0),
                    )
                    .optional()?
            } else {
                Some(transaction.query_row(
                    "SELECT json FROM events WHERE rowid = ?1",
                    [candidate.rowid],
                    |row| row.get(0),
                )?)
            };
            let Some(json) = json else { continue };
            let event: Event = serde_json::from_str(&json)?;
            if !filter.match_event(&event, Default::default()) {
                continue;
            }
            let (event_sources, event_searches) = read_metadata(transaction, candidate.rowid)?;
            if let Some(requested) = sources
                && !event_sources
                    .iter()
                    .any(|source| requested.contains(source))
            {
                continue;
            }
            union.insert(
                event.id,
                EventRecord::with_searches(Arc::new(event), event_sources, event_searches),
            );
            matched += 1;
            if limit.is_some_and(|limit| matched >= limit) {
                break;
            }
        }
    }
    let mut records: Vec<_> = union.into_values().collect();
    records.sort_by(|left, right| left.event().cmp(right.event()));
    Ok(records)
}

fn read_metadata(
    transaction: &Transaction<'_>,
    event: i64,
) -> Result<(BTreeSet<Source>, BTreeSet<SearchProvenance>), SqliteEventStoreError> {
    let mut statement = transaction.prepare(
        "SELECT 0 AS metadata, s.source, r.url, NULL AS text \
         FROM sources AS s LEFT JOIN relays AS r ON r.source = s.source WHERE s.event = ?1 \
         UNION ALL \
         SELECT 1 AS metadata, s.relay, r.url, s.text \
         FROM searches AS s JOIN relays AS r ON r.source = s.relay WHERE s.event = ?1 \
         ORDER BY metadata, 2, 3, 4",
    )?;
    let mut rows = statement.query([event])?;
    let mut sources = BTreeSet::new();
    let mut searches = BTreeSet::new();
    while let Some(row) = rows.next()? {
        let metadata: i64 = row.get(0)?;
        let source: i64 = row.get(1)?;
        let url: Option<String> = row.get(2)?;
        if metadata == 0 {
            if source == 0 {
                sources.insert(Source::Local);
                continue;
            }
            let url = url.ok_or_else(|| {
                SqliteEventStoreError::InvalidDatabase("relay source has no URL".to_owned())
            })?;
            let url = RelayUrl::parse(&url).map_err(|error| {
                SqliteEventStoreError::InvalidDatabase(format!("invalid relay URL: {error}"))
            })?;
            sources.insert(Source::Relay(url));
            continue;
        }
        let url = url.ok_or_else(|| {
            SqliteEventStoreError::InvalidDatabase("search provenance has no relay URL".to_owned())
        })?;
        let relay = RelayUrl::parse(&url).map_err(|error| {
            SqliteEventStoreError::InvalidDatabase(format!("invalid relay URL: {error}"))
        })?;
        searches.insert(SearchProvenance::new(relay, row.get::<_, String>(3)?));
    }
    Ok((sources, searches))
}

#[cfg(test)]
#[allow(deprecated)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    use fava_event_model::ManualClock;
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

    use super::*;

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);
    static TRACED_STATEMENTS: AtomicUsize = AtomicUsize::new(0);
    static TRACE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn trace_statement(_: &str) {
        TRACED_STATEMENTS.fetch_add(1, Ordering::Relaxed);
    }

    fn path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "fava-sqlite-{label}-{}-{}.db",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn clock() -> ManualClock {
        ManualClock::new(Timestamp::from_secs(1_000_000))
    }

    fn cleanup(path: &Path) {
        let _ = fs::remove_file(path);
        for suffix in ["-wal", "-shm"] {
            let mut value = path.as_os_str().to_owned();
            value.push(suffix);
            let _ = fs::remove_file(PathBuf::from(value));
        }
    }

    #[test]
    fn bundled_sqlite_version_is_pinned() {
        let connection = Connection::open_in_memory().unwrap();
        let version: String = connection
            .query_row("SELECT sqlite_version()", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, "3.53.2");
    }

    #[test]
    fn ordered_preserves_unsigned_order_at_boundaries() {
        let values = [0, 1 << 63, u64::MAX];
        let mapped = values.map(ordered);
        assert!(mapped[0] < mapped[1]);
        assert!(mapped[1] < mapped[2]);
        assert_eq!(mapped, [i64::MIN, 0, i64::MAX]);
    }

    #[test]
    fn open_rejects_invalid_files_without_changing_them() {
        let missing = path("missing");
        assert!(SqliteEventStore::open(&missing, clock()).is_err());
        assert!(!missing.exists());

        let empty = path("empty");
        fs::write(&empty, []).unwrap();
        let before = fs::read(&empty).unwrap();
        assert!(SqliteEventStore::open(&empty, clock()).is_err());
        assert_eq!(fs::read(&empty).unwrap(), before);
        fs::remove_file(&empty).unwrap();

        let incomplete = path("incomplete");
        {
            let connection = Connection::open(&incomplete).unwrap();
            connection
                .pragma_update(None, "journal_mode", "WAL")
                .unwrap();
            connection.execute_batch(SCHEMA).unwrap();
            connection.execute("DROP TABLE tags", []).unwrap();
        }
        let before = fs::read(&incomplete).unwrap();
        assert!(SqliteEventStore::open(&incomplete, clock()).is_err());
        assert_eq!(fs::read(&incomplete).unwrap(), before);
        cleanup(&incomplete);

        let non_wal = path("non-wal");
        {
            let connection = Connection::open(&non_wal).unwrap();
            connection.execute_batch(SCHEMA).unwrap();
        }
        let before = fs::read(&non_wal).unwrap();
        assert!(SqliteEventStore::open(&non_wal, clock()).is_err());
        assert_eq!(fs::read(&non_wal).unwrap(), before);
        cleanup(&non_wal);
    }

    #[test]
    fn query_plans_use_driver_indexes_without_temp_sorting() {
        let path = path("plans");
        let store = SqliteEventStore::create(&path, clock()).unwrap();
        let connection = store.inner.writer.lock().unwrap();
        let statements = [
            (
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_all WHERE rank >= 0 AND rank <= 1 ORDER BY rank, id LIMIT 32",
                "events_all",
            ),
            (
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author WHERE author = x'00' AND rank >= 0 AND rank <= 1 ORDER BY rank, id LIMIT 32",
                "events_by_author",
            ),
            (
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_kind WHERE kind = 1 AND rank >= 0 AND rank <= 1 ORDER BY rank, id LIMIT 32",
                "events_by_kind",
            ),
            (
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY events_by_author_kind WHERE author = x'00' AND kind = 1 AND rank >= 0 AND rank <= 1 ORDER BY rank, id LIMIT 32",
                "events_by_author_kind",
            ),
            (
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY sqlite_autoindex_tags_1 JOIN events AS e ON e.rowid=t.event WHERE t.letter='t' AND t.value='x' AND t.kind=1 AND t.rank >= 0 AND t.rank <= 1 ORDER BY t.rank,t.id LIMIT 32",
                "USING PRIMARY KEY",
            ),
            (
                "SELECT t.event, t.rank, t.id, e.expiration FROM tags AS t INDEXED BY tags_by_value_rank JOIN events AS e ON e.rowid=t.event WHERE t.letter='t' AND t.value='x' AND t.rank >= 0 AND t.rank <= 1 ORDER BY t.rank,t.id LIMIT 32",
                "tags_by_value_rank",
            ),
            (
                "SELECT s.event, s.rank, s.id, e.expiration FROM sources AS s INDEXED BY sqlite_autoindex_sources_1 JOIN events AS e ON e.rowid=s.event WHERE s.source=0 AND s.rank >= 0 AND s.rank <= 1 ORDER BY s.rank,s.id LIMIT 32",
                "USING PRIMARY KEY",
            ),
            (
                "SELECT rowid, rank, id, expiration FROM events INDEXED BY sqlite_autoindex_events_1 WHERE id=x'00'",
                "sqlite_autoindex_events_1",
            ),
        ];
        for (sql, index) in statements {
            let details: Vec<String> = connection
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap()
                .query_map([], |row| row.get(3))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let plan = details.join(" | ");
            assert!(plan.contains(index), "{index}: {plan}");
            assert!(!plan.contains("TEMP B-TREE"), "{index}: {plan}");
        }
        drop(connection);
        drop(store);
        cleanup(&path);
    }

    #[test]
    fn tag_driver_ranges_include_kinds_and_keep_the_cap() {
        let values = ["x".to_owned(), "y".to_owned()].into_iter().collect();
        let kinds = [Kind::TextNote, Kind::Reaction].into_iter().collect();
        let drivers = tag_drivers("p", &values, Some(&kinds)).unwrap();
        assert_eq!(drivers.len(), 4);
        assert!(
            drivers
                .iter()
                .all(|driver| matches!(driver, Driver::Tag(_, _, Some(_))))
        );

        let drivers = tag_drivers("p", &values, None).unwrap();
        assert_eq!(drivers.len(), 2);
        assert!(
            drivers
                .iter()
                .all(|driver| matches!(driver, Driver::Tag(_, _, None)))
        );

        let values: BTreeSet<_> = (0..=MAX_RANGES / 2)
            .map(|value| value.to_string())
            .collect();
        assert!(tag_drivers("p", &values, Some(&kinds)).is_none());
    }

    #[test]
    fn tag_kind_driver_does_not_read_other_kinds() {
        let path = path("tag-kind-limit");
        let store = SqliteEventStore::create(&path, clock()).unwrap();
        let keys = Keys::generate();
        let tagged = Keys::generate().public_key();
        let deliveries: Vec<_> = (0..104)
            .map(|index| {
                let kind = if index < 100 {
                    Kind::Custom(6)
                } else {
                    Kind::TextNote
                };
                Delivery {
                    event: Arc::new(
                        EventBuilder::new(kind, index.to_string())
                            .tag(Tag::public_key(tagged))
                            .custom_created_at(Timestamp::from_secs(index))
                            .finalize(&keys)
                            .unwrap(),
                    ),
                    source: Source::Local,
                    searches: Default::default(),
                }
            })
            .collect();
        store.save(&deliveries).unwrap();

        RANGE_ROWS_READ.set(0);
        let results = store
            .query(
                &[Filter::new()
                    .pubkey(tagged)
                    .kinds([Kind::TextNote, Kind::Reaction])
                    .limit(50)],
                None,
            )
            .unwrap();
        assert_eq!(results.len(), 4);
        assert_eq!(RANGE_ROWS_READ.get(), 4);
        drop(store);
        cleanup(&path);
    }

    fn save_statement_count(existing: usize) -> usize {
        let path = path("save-count");
        let store = SqliteEventStore::create(&path, clock()).unwrap();
        {
            let mut connection = store.inner.writer.lock().unwrap();
            let transaction = connection.transaction().unwrap();
            for index in 0..existing {
                let mut id = vec![0; 32];
                id[..8].copy_from_slice(&(index as u64).to_be_bytes());
                transaction
                    .execute(
                        "INSERT INTO events (id, rank, author, kind, expiration, json) \
                     VALUES (?1, ?2, zeroblob(32), 1, NULL, '{}')",
                        params![id, index as i64],
                    )
                    .unwrap();
            }
            transaction.commit().unwrap();
        }
        let keys = Keys::generate();
        let delivery = Delivery {
            event: Arc::new(
                EventBuilder::new(Kind::TextNote, "counted")
                    .custom_created_at(Timestamp::from_secs(999_999))
                    .finalize(&keys)
                    .unwrap(),
            ),
            source: Source::Local,
            searches: Default::default(),
        };
        TRACED_STATEMENTS.store(0, Ordering::Relaxed);
        {
            store
                .inner
                .writer
                .lock()
                .unwrap()
                .trace(Some(trace_statement));
        }
        store.save(&[delivery]).unwrap();
        {
            store.inner.writer.lock().unwrap().trace(None);
        }
        let count = TRACED_STATEMENTS.load(Ordering::Relaxed);
        drop(store);
        cleanup(&path);
        count
    }

    #[test]
    fn save_statement_count_does_not_grow_with_store_size() {
        let _guard = TRACE_TEST_LOCK.lock().unwrap();
        let at_one_thousand = save_statement_count(1_000);
        let at_twenty_thousand = save_statement_count(20_000);
        assert_eq!(at_one_thousand, at_twenty_thousand);
        assert_eq!(at_one_thousand, 7);
    }

    #[test]
    fn kind_limit_reads_only_the_requested_results() {
        let _guard = TRACE_TEST_LOCK.lock().unwrap();
        let path = path("limit");
        let store = SqliteEventStore::create(&path, clock()).unwrap();
        let keys = Keys::generate();
        let deliveries: Vec<_> = (0..100)
            .map(|index| Delivery {
                event: Arc::new(
                    EventBuilder::new(Kind::TextNote, index.to_string())
                        .custom_created_at(Timestamp::from_secs(index))
                        .finalize(&keys)
                        .unwrap(),
                ),
                source: Source::Local,
                searches: Default::default(),
            })
            .collect();
        store.save(&deliveries).unwrap();
        let mut reader = open_reader(&path).unwrap();
        reader.trace(Some(trace_statement));
        store.inner.readers.lock().unwrap().push(reader);
        TRACED_STATEMENTS.store(0, Ordering::Relaxed);
        RANGE_ROWS_READ.set(0);
        let results = store
            .query(&[Filter::new().kind(Kind::TextNote).limit(50)], None)
            .unwrap();
        assert_eq!(results.len(), 50);
        assert_eq!(RANGE_ROWS_READ.get(), 51);
        assert_eq!(TRACED_STATEMENTS.load(Ordering::Relaxed), 104);
        drop(store);
        cleanup(&path);
    }
}
