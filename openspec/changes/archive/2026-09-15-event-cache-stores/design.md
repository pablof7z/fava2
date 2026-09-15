## Context

See proposal.md for why. What constrains the design, read at `ef6e1f5`:

- **The rules today.** `decide_accept` (`crates/fava-events/src/lib.rs:1494`), `apply_deletion_facts` (`:1681`), `decide_expire` (`:1562`) and `rebuild_indexes` (`:1741`).
- **Visibility is monotone.** A winner changes only to a newer version; expiry and both kinds of deletion only grow. So an event becomes visible only when it arrives, a hidden event never returns, and a store needs to keep only visible events, plus the winner and deletion facts that decide re-arrivals.
- **What nostr 0.45.3 already provides:**
  - `Filter::match_event` and `MatchEventOptions` (`filter/mod.rs:32-48`, `:674`);
  - `impl Ord for Event`: `created_at` descending, then id ascending (`event/mod.rs:106-118`);
  - `Event::coordinate` (`:257`), `Tags::expiration` and `Event::is_expired_at` (`:247`);
  - `Tags::event_ids`, `Tags::coordinates` (`event/tag/list.rs:152-210`), `Tag::single_letter_tag`, `Tag::content`;
  - `Kind::is_ephemeral`, and `Coordinate` with `Ord` and `Hash`.

  It has no NIP-09 applicability rule and no record of where an event was received.
- **Today's query** (`lib.rs:180-249`) collects every candidate of one index family, sorts and truncates. An event carrying two requested tag values is counted twice against `limit`. `query(filters, required_occurrences)` already restricts results to relays.
- **The fixture blocks new SQLite.**
  - The root member `crates/fava-e2e-relay-fixture` exists only so `nostr-rs-relay` 0.8.12 enters the root `Cargo.lock`, from which crate_universe builds `//:nostr-rs-relay` (`BUILD.bazel:29-31`).
  - That pulls `libsqlite3-sys` 0.23.2; every `libsqlite3-sys` declares `links = "sqlite3"`.
  - `verse_groups_relay_crates` shows a second crate repository with its own lockfile (`MODULE.bazel:61-68`).
  - crates.io's latest is `rusqlite` 0.40.2 → `libsqlite3-sys` 0.38.2, bundling SQLite 3.53.2. Its `array` feature provides `rarray`. `SQLITE_MAX_VARIABLE_NUMBER` is 32766.
- **Durability.** None is wanted (the user). redb 3.1 offers `Durability::None` and `Immediate` (`src/transactions.rs:362-369`); pages are freed only at a durable commit (`:1656-1657`). A `FailingSync` storage backend already exists in the redb tests (`crates/fava-event-store-redb/src/lib.rs:495-528`).
- **Existing tests to keep:** `crates/fava-event-store-memory/tests/conformance.rs` covers arrival-order independence, indexed against full-scan queries, expiry and overlapping reads.
- **Snapshots must not hold storage:** `crates/fava/tests/shutdown_release.rs:376-437`.

## Goals / Non-Goals

**Goals:**
- a cache that events are sent into and queries are asked of, applying every Nostr rule itself;
- native indexed support for every NIP-01 filter field and for source restriction, implemented by the store;
- save cost O((1 + indexed tags + deletion targets) · log N); query cost bounded by the ranges a filter names and its `limit`;
- one engine — SQLite — proven against the conformance suite, which is also the path a future engine takes when one returns.

**Non-Goals:**
- `fava-events` and wiring the cache into Fava (`event-ingest-matching`);
- scopes (`scoped-operations` maps a `Scope` onto the source restriction);
- full-text search indexes, planner statistics, eviction;
- reading the old redb layout.

## Decisions

### 1. Crates and the shared model

```text
nostr ◄── fava-event-model ◄── fava-event-store (types only) ◄── fava-event-store-sqlite
                   ▲
                   └── fava-events (event-ingest-matching)
```

**`fava-event-model`** holds what nostr lacks and both sides need:

```rust
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source { Local, Relay(RelayUrl) }
#[derive(Clone, Debug)]
pub struct Delivery { pub event: Arc<Event>, pub source: Source }
#[derive(Clone, Debug)]
pub struct EventRecord { event: Arc<Event>, sources: Arc<BTreeSet<Source>> }  // new, event, event_arc, sources
pub fn deletes(deletion: &Event, target: &Event) -> bool;  // kind 5, same author, and an `e` tag naming target
                                                           // or an `a` tag naming target's coordinate at or after its created_at
pub trait Clock { … }  pub struct SystemClock;  pub struct ManualClock;   // moved from fava-events
```

- **Clock.** The `Clock` trait, `SystemClock` and `ManualClock` move unchanged from `crates/fava-events/src/lib.rs:606-690`, with their `tokio` dependency (`sync`, `time`). Stores read only `now`. One clock instance is given to the store and to `fava-events` by the assembly; tests pass one `ManualClock` to both.
- **Order.** Replacement ties and result order are nostr's `Ord for Event`. There is no hand-written comparator.
- **`fava-event-store`** is types only: the trait below. A future engine joins by implementing the trait and passing the conformance suite; nothing above `fava-event-store` knows which engine is present.
- **Crate names.** The `fava-event-store-*` names are kept.

### 2. The contract

```rust
pub trait EventStore: Clone + Send + Sync + 'static {
    type Error: std::error::Error + Send + Sync + 'static;
    /// Stores already verified deliveries in order, applying every Nostr rule, all or nothing.
    fn save(&self, deliveries: &[Delivery]) -> Result<(), Self::Error>;
    /// Stored events matching any filter, in `Event` order; with `sources`, only events
    /// received from one of them.
    fn query(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>) -> Result<Vec<EventRecord>, Self::Error>;
    /// Distinct stored events matching any filter, ignoring `limit`.
    fn count(&self, filters: &[Filter], sources: Option<&BTreeSet<Source>>) -> Result<u64, Self::Error>;
}
```

- **Reading by id** is `query(&[Filter::new().ids(ids)], None)`.
- **Consistency.** Each method is one consistent read or one transaction.
- **Construction.** Every store is generic over the model's clock, `Store<C: Clock = SystemClock>`, and its constructors take the clock. The contract promises no durability (decision 6).

### 3. The save algorithm every store implements

Every store implements this algorithm natively (decision 7). `now` is its clock; every reading is nostr's or `deletes`.

```text
save(deliveries):
  delete every stored event with expiration < now (from the expiration index), with its index entries and sources
  for d in deliveries, in order:
    e = d.event
    if e.kind.is_ephemeral(): skip
    if e.id is stored: add d.source to its sources; continue
    keep = true
    if c = e.coordinate():
        if c's winner key orders before e: keep = false
        else: set c's winner key to e's; delete the previous winner's stored event, if any
    if e.kind == 5:
        for id in e.tags.event_ids(): record (id, e.pubkey); delete the stored event t with deletes(e, t)
        for c in e.tags.coordinates() by e.pubkey:
            raise c's deleted-until to e.created_at; delete c's stored winner t with deletes(e, t)
    if e.is_expired_at(now) or (e.id, e.pubkey) is recorded as deleted
       or (c and e.created_at <= deleted-until(c)): keep = false
    if keep: store e with d.source, its index entries, and its expiration if any
```

- **Only visible events are stored.** A hidden event's row is deleted at once.
- **Facts that outlive rows.** Winner keys, deletion records and deleted-until times are never deleted. They decide every re-arrival, so a hidden event arriving again is simply hidden again.
- **Already hidden on arrival.** An event already superseded, deleted or expired still applies its effects: it becomes its coordinate's winner if newer, and a deletion records its facts.

### 4. NIP-01 filters

A query matches exactly what `Filter::match_event` matches.

| Field | Support |
| --- | --- |
| `ids` | point lookups |
| `authors`, `kinds` | index by author, kind, or author and kind |
| `#<letter>` (52 letters) | index by (letter, value); letters are ANDed, one drives the scan |
| `since`, `until` | inclusive range bounds on every scan |
| `limit` | stops the ordered scan after `limit` distinct matches |
| `search` | checked per candidate by nostr's rule; no text index, since NIP-50 ranking is relay-defined and subscriptions send search to relays |
| empty sets | as nostr: empty `ids`/`authors`/`kinds` constrain nothing, an empty tag set matches nothing |
| prefixes | not supported: nostr's `Filter` holds full values |

Filters are ORed: results are unioned by id and sorted in `Event` order.

One deliberate change from today: `limit` counts distinct events.

### 5. Indexes and query execution

Every store keeps six ordered indexes over its stored events, each key ending in the order key (created_at descending, id ascending):

| Index | Key |
| --- | --- |
| all | order key |
| author | author, order key |
| kind | kind, order key |
| author-kind | author, kind, order key |
| tag | letter, value, kind, order key; plus letter, value, order key when no kinds are named |
| source | source, order key |

The **source index** doubles as the record of an event's sources. A restricted query over a small set of relays, such as browsing what one relay has, is a set of source ranges rather than a scan of the kind index checking sources. It costs one entry per (event, source).

**Choosing the driving index.** Each store takes the first family, in this order, with at most 4,096 ranges:
1. `ids` (point lookups);
2. a tag `e`, `p`, `a` or `q` (the letter with the fewest values);
3. `authors` with `kinds`;
4. `authors`;
5. the source restriction;
6. another tag letter;
7. `kinds`;
8. all.

A tag-driven filter that names kinds uses one range per `(letter, value, kind)`,
so the product of tag values and kinds counts against the 4,096-range cap. A
tag-driven filter without named kinds uses one `(letter, value)` range through
the no-kind tag index, spanning all kinds as before.

**Execution** is the same shape in the store:
- **Ranges.** One ordered cursor per range, from `until` to `since`.
- **Merge.** A newest-first merge that skips repeated keys, pulled lazily.
- **Checks per candidate:** remaining fields, expiry (`expiration < now` skips it), the source restriction, and `match_event` with `MatchEventOptions { tags: false }` plus a tag check against the event's tag set built once.
- **Stop.** The merge stops at `limit` matches.

Costs, with r ranges and c candidates examined:

| Case | Cost |
| --- | --- |
| a filter driven by ranges | O(r · log N + c · log r) |
| … with every condition in the driving index | c ≤ `limit` + r |
| match-everything with `limit` L | O(log N + L) |

`count` runs the same plan without `limit`.

### 6. Expiry and durability

- **Expiry.** Reads skip candidates whose expiration has passed, reading the expiration from the index entry or the row header without decoding JSON. Every save first deletes expired events. There is no timer and no read-time scan of the expiration index.
- **Durability:** SQLite runs WAL with `synchronous = NORMAL`, which never corrupts the database. A crash may lose recent saves; the file still opens.

### 7. Store layout

**Relays** are interned to small integers in a `relays` table; `Source::Local` is 0. Sources are read lazily, only for results.

**`fava-event-store-sqlite`** (new). The save algorithm is SQL statements sequenced by Rust: winner upserts, deletes for hidden events, inserts for stored ones. Tag rows are computed in Rust with `Tag::single_letter_tag()` and `Tag::content()`.

```sql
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
CREATE TABLE IF NOT EXISTS winners (kind INTEGER NOT NULL, author BLOB NOT NULL, identifier TEXT NOT NULL,
  rank INTEGER NOT NULL, id BLOB NOT NULL, PRIMARY KEY (kind, author, identifier)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deletions (id BLOB NOT NULL, author BLOB NOT NULL, PRIMARY KEY (id, author)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS deleted_until (kind INTEGER NOT NULL, author BLOB NOT NULL, identifier TEXT NOT NULL,
  until INTEGER NOT NULL, PRIMARY KEY (kind, author, identifier)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS expirations (expiration INTEGER NOT NULL, event INTEGER NOT NULL,
  PRIMARY KEY (expiration, event)) WITHOUT ROWID;
```

- **Row shapes.** `events` is a rowid table (contact lists are too large for `WITHOUT ROWID`); its secondary indexes carry the rowid and `expiration`, so a range scan is covering until an accepted row's JSON is read. Every stored `u64` goes through `ordered(v) = (v ^ 1 << 63) as i64`; `rank = ordered(!created_at)`.
- **The winner rule** is one upsert: `INSERT INTO winners … ON CONFLICT DO UPDATE SET rank = excluded.rank, id = excluded.id WHERE (excluded.rank, excluded.id) < (winners.rank, winners.id)`. One changed row means the new event won, and the previous winner's rows are deleted.
- **Queries.** One keyset statement per range, the same shape as memory and redb: `… WHERE <driver> AND (rank, id) > (?, ?) AND rank <= ? ORDER BY rank, id LIMIT ?`, with `(rank, id) > …` omitted on the first page. Pages start at 32 and double to 1,024, merged in Rust. A set passed to SQL (`ids`, or `kinds` checked in SQL) goes through `rarray`, so a set is one parameter whatever its size.
- **Connections.** Every connection sets `busy_timeout = 5000` and `synchronous = NORMAL`; readers set `query_only`. One writer connection, and a pool of readers each running one read transaction per call.
- **`create` and `open`.** `create` sets WAL and the schema; `open` requires them and writes nothing.

### 8. The latest SQLite, and moving the fixture

- **Dependency.** `rusqlite = { version = "=0.40.2", features = ["bundled", "array"] }`, which bundles SQLite 3.53.2.
- **The fixture** moves to `fixtures/nostr-rs-relay/`, its own Cargo workspace. Its `Cargo.lock` is copied from the root and pruned with `cargo tree --offline`, so versions do not change.
- **Bazel.** `MODULE.bazel` gains `crate.from_cargo(name = "nostr_rs_relay_crates", …)`, the `nostr-rs-relay` annotation moves to it, and `//:nostr-rs-relay` points at `@nostr_rs_relay_crates//:nostr-rs-relay__nostr-rs-relay`.
- **Root cleanup.** The root drops the member and the `nostr-rs-relay` dependency.
- **Network.** Fetching `rusqlite` 0.40.2 needs network once; every gate after that runs offline.
- **The builder verifies:**
  - `cargo tree -i libsqlite3-sys` shows 0.38.2 only;
  - `//:nostr-rs-relay` builds offline, and the ordinary e2e checks pass;
  - `SELECT sqlite_version()` is `3.53.2`.

### 9. Interim until `event-ingest-matching`

SQLite is the only new-contract engine. The old `MemoryEventStore` and `RedbEventStore` at the crate roots of `fava-event-store-memory` and `fava-event-store-redb` stay untouched and frozen — they back today's tests, examples and assembly through the old `fava_events::EventStore` contract. `event-ingest-matching` migrates `Events` onto the new `save/query` contract and then **deletes both crates entirely** (the directive: do not keep multiple implementations up to date; engines return later through the trait and the conformance suite).

`fava-events` deletes its clock definitions and re-exports the model's (`pub use fava_event_model::{Clock, ManualClock, SystemClock}`), so its callers compile unchanged. `event-ingest-matching` removes the re-export and its callers import from `fava-event-model`.

### 10. Tests and measurements

The test code lives in `crates/fava-event-store/tests/`, with the store as a dev-dependency.
- **Conformance** (`conformance.rs`): every case runs as `sqlite::case` on a fresh store with a `ManualClock`. The suite is engine-agnostic: a future engine runs the same cases by invoking `conformance!(engine, …)`.
  - **Ported cases:** from `crates/fava-event-store-memory/tests/conformance.rs`: arrival-order independence, indexed against full-scan queries, expiry, overlapping reads.
  - **New cases:** every filter field, source restriction, the rules and ephemeral kinds, close and reopen, and a crash (a child process aborts mid-save).
  - **Store failure:** a failing write makes `save` return the error and store nothing, proving "the store fails".
- **Operation counts.** The store counts its own table operations in unit tests (a `#[cfg(test)]` counter; `Connection::trace` for SQLite). One save of the same events makes the same count at 1,000 and 20,000 events, and a `limit: 50` kind query reads at most 50 entries plus one per range.
- **Benchmark** (`bench.rs`, `#[ignore]`, release): at N in {10k, 100k, 1M}: fill; single saves; saves of 500 and 5,000; 14 filter shapes; file size. It reads JSONL from `event-samples` (decision 11). The "before" numbers come from a throwaway run of today's `Events::accept` and `current().query` at `ef6e1f5`, over the same file.

### 11. Benchmark data

`examples/crates/event-samples` has two binaries:
- **`sign-events --count N --out FILE [--from REAL.jsonl]`** signs N events with `fava-signer-local`:
  - **accounts:** at least 100,000, with Zipf-distributed activity;
  - **payloads:** real content, tags and kinds re-signed from `--from`, with `p`, `e` and `a` references rewritten onto generated accounts and events; follow lists sized so a follow feed matches 1–5% of events;
  - **timestamps:** spread over 30 days, out of order.
- **`fetch-events --out FILE [--limit N]`** pulls kinds 0, 1, 3, 5, 6, 7, 9735, 10002 and 30023 from wss://relay.damus.io and wss://relay.primal.net through `RelayPool` and `WebSocketTransport`. Its relay context's event acceptor calls `Event::verify` and appends each event to the file. Run by hand; never in CI.

### Store API, before and after

| Before (`fava-events` at `ef6e1f5`) | After |
| --- | --- |
| `EventStore { read() -> EventsSnapshot, transact(decide) }` | `EventStore { save(&[Delivery]), query(filters, sources), count(filters, sources) }` |
| `EventStoreDecision`, `EventStoreMutation`, `EventStoreTransactionError`, codec | removed |
| `EventCoordinate` | nostr's `Coordinate` |
| `EventsSnapshot::{query, query_full_scan, record, winner, revision, accepted_len, visible_len, earliest_expiration, changes_since, retain_changes}` | `query`, `count` |
| `EventRecord::occurrences` (relays) | `EventRecord::sources` (relays and `Local`) |
| `with_change_limit` | removed; stores take a `Clock` |

### Complexity

N = stored events; t = indexed tags of the event concerned.

| Path | Cost |
| --- | --- |
| save one new event | O((1 + t) · log N) + encoding that event |
| … replacing a winner / deleting | + O((1 + t_hidden) · log N) per hidden event |
| duplicate of a stored event | O(log N) |
| batch of B | the sum of its events, one transaction |
| D expired events | O(D · (1 + t) · log N), inside the next save |
| query | decision 5 |

## Risks / Trade-offs

- **[One engine is a single point of evolution]** → The contract plus the conformance suite are the seam: an engine that returns later proves itself against the same cases; nothing else changes.
- **[nostr's readings differ from today's in edge cases]** → First `expiration` tag only; expired strictly after the time; hex-only `e` tags; `kind:pubkey:d` `a` tags. One source of truth.
- **[Hidden events cannot be read by id]** → Nothing needs them: `replaceable-update` reads its update from Publications (`event-ingest-matching`).
- **[A crash loses recent saves]** → Accepted: it is a cache.
- **[The fixture move touches Bazel]** → Verified by building `//:nostr-rs-relay` offline and running the ordinary e2e checks.

## Migration Plan

Old `events.redb` files are not read: delete them and the cache refills. Rolling back is a revert.
