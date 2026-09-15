## Why

The event cache is slow and shaped by one implementation:
- **Accepting one event** clones the whole `EventsSnapshot` and rebuilds every index (`crates/fava-events/src/lib.rs:1494-1600`, `:1741-1792`), so each accept is O(N log N).
- **`RedbEventStore`** keeps the whole cache as one JSON value, re-encoded on every commit (`crates/fava-event-store-redb/src/lib.rs:185-219`).
- **Queries** run over an in-memory copy, with one index family per filter and no range bounds.

The user's model separates the cache from the ingester:
- **The cache** is a store that events are sent into and queries are asked of. It applies every Nostr rule itself, NIP-40 expiry included, and answers any NIP-01 filter from its own indexes.
- **`fava-events`** matches incoming events to active observers (`event-ingest-matching`).

## What Changes

- **New `fava-event-model`:** the values and helpers both the stores and `fava-events` need, which nostr 0.45 lacks:
  - `Delivery { event, source }` and `Source::{Local, Relay(RelayUrl)}`;
  - `EventRecord` (an event and its sources);
  - `deletes` (whether a NIP-09 deletion applies);
  - the one `Clock`, with `SystemClock` and `ManualClock`.

  Everything else comes from nostr: `Filter::match_event`, `impl Ord for Event` (newest first, then lowest id), `Event::coordinate`, `Tags::expiration`, `Event::is_expired_at`, `Tags::event_ids`, `Tags::coordinates`, `Kind::is_ephemeral`.
- **New `fava-event-store`:** types only. It defines the `EventStore` trait a store crate provides:
  - `save(&[Delivery])`;
  - `query(filters, sources)` and `count(filters, sources)`, where `sources` optionally restricts results to events received from given sources (today's `required_occurrences`).
- **Stores keep only visible events.** An event is stored while it is visible and deleted when it is hidden. The winner and deletion tables decide what happens when it arrives again. An event already expired on arrival applies its effects and stores nothing. Ephemeral events are never stored.
- **SQLite is the only engine for now.** A store implements the save algorithm and query execution itself, in SQL: SQLite in `crates/fava-event-store-sqlite` with the latest `rusqlite` (0.40.2, bundled SQLite 3.53.2). The `nostr-rs-relay` e2e fixture moves out of the workspace's Cargo graph, so its `links = "sqlite3"` no longer conflicts. Other engines are deliberately NOT built now — one implementation to keep correct during active development; an engine returns later by implementing the trait and passing the conformance suite, with nothing else in fava aware of it.
- **BREAKING** the SQLite store is a new implementation under its final name, taking over the cache when `event-ingest-matching` wires `Events` to the new contract. The old `fava-event-store-memory` and `fava-event-store-redb` crates get no new implementations and are **deleted entirely** by `event-ingest-matching` when the old `fava_events::EventStore` contract dies (their old-contract types back today's tests and examples until that migration lands).
- **No durability promise:** SQLite runs WAL with `synchronous = NORMAL`.
- **Tests.** One conformance suite over the trait — including the cases ported from today's memory conformance file — which is also the path a future engine takes to prove itself. No multi-store differential (there is one engine).
- **New `examples/crates/event-samples`:**
  - `sign-events` signs about 1M events with fava's signer, over at least 100k accounts with Zipf activity;
  - `fetch-events` pulls real events from wss://relay.damus.io and wss://relay.primal.net, run by hand.
- **Benchmark:** saves and 14 filter shapes at 10k, 100k and 1M events over the SQLite store. The "before" numbers come from `ef6e1f5`'s `Events::accept` and `current().query` over the same file.

## Capabilities

### New Capabilities

- `event-cache`:
  - the Nostr rules, expiry and ephemeral kinds;
  - NIP-01 filter support, order and index-only execution;
  - source restriction;
  - batch saves, counts, consistent reads and cost;
  - the store engine (SQLite), and reopening a store file.

### Modified Capabilities

None.

## Impact

- **Crates:** new `fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `examples/crates/event-samples`. `fava-events` replaces its clock definitions with a re-export of the model's; its callers are unchanged.
- **Old store crates:** `fava-event-store-memory` and `fava-event-store-redb` are not extended with `cache` modules. They keep their old-contract implementations, frozen, until `event-ingest-matching` migrates `Events` to the new contract and deletes both crates entirely (workspace members, bazel targets, parity/symbol-gate entries, dev-dependencies across ~12 crates, and the e2e examples' store choice). The `redb` workspace dependency itself stays: `fava-publications-redb` still uses it.
- **Fixture:** `crates/fava-e2e-relay-fixture` becomes `fixtures/nostr-rs-relay/`, a Cargo workspace with its own lock, built by a second `crate.from_cargo` repository for `//:nostr-rs-relay`.
- **Dependencies:** `rusqlite = "=0.40.2"` (features `bundled`, `array`), fetched once with network; `rand = "=0.10.2"` (no default features, already locked through nostr) for seeded generators.
- **Docs:** READMEs of the new crates and the store; `docs/testing.md` (fixture preparation).
- **Order:** this change lands first, then `event-ingest-matching` (which now also deletes both old store crates), then `scoped-operations`.

## Obsolete after this change

- the root workspace member `crates/fava-e2e-relay-fixture`, and the `nostr-rs-relay` workspace dependency;
- the clock definitions in `fava-events` (moved to `fava-event-model`).

Obsolete once `event-ingest-matching` lands (recorded here so the split is unambiguous):
- the old `fava_events::EventStore` implementations in memory and redb, **and both crates entirely**;
- `crates/fava-event-store-memory/tests/conformance.rs` once its cases are ported (ported by this change);
- `fava-events`' clock re-export: `event-ingest-matching` removes it and its callers import from `fava-event-model`.