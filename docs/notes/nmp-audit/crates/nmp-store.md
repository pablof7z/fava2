[← Top](../README.md) | [← Storage & Reactivity](../domains/storage-and-reactivity.md)

# `nmp-store` vs `fava2` Storage Crates

**Verdict:** 6 narrow `fava2` crates (`fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, `fava-publications-store-json`, `fava-publications-store-memory` — 3,214 LOC incl. tests) replace `nmp-store`'s 19,750-LOC 26-table `redb` monolith (~6× smaller) with pluggable backends. Port 1 durability fix ([Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md)) and 6 indexing/consistency/hygiene fixes ([Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md)).

- [Overview](#overview)
- [Verified Learnings](#verified-learnings)
- [Rejected / Superseded](#rejected--superseded)
- [Where `fava2` Wins](#where-fava2-wins)

## Overview

| Dimension | `nmp-store` | `fava2` Storage Crates (6 crates) |
|---|---|---|
| **Source LOC** | 19,750 LOC (28 files, tests deleted) | 3,214 LOC (11 files, incl. unit tests) |
| **Backends** | Hardcoded `redb` 4.1 | Pluggable `StoreBackend` (`sqlite`, `memory`) + `PublicationStore` (`json`, `memory`) |
| **Persistence** | 26 `redb` tables (events + LSM postings + coverage + publish queue + semantic edits) | 5 SQLite tables (`events`, `event_tags`, `event_relays`, `coordinates`, `deleted_ids`) + `<id>.json` files |

## Verified Learnings

| Finding | Live `fava2` Location | Issue & Minimal Fix | Plan |
|---|---|---|---|
| **Non-atomic `JsonPublicationStore::save`** | `crates/publications-store/json/src/lib.rs:37-48, 63`; `crates/fava/src/lib.rs:184` | `fs::write` overwrites `<id>.json` in place; a mid-write crash leaves a truncated `.json` file that aborts `Fava::new()` on every restart (`1127/transcript^191` specified temp write + rename, omitted in `24bd2ea1`). Write `<id>.json.<pid>.<seq>.tmp` (ignored by `load()`'s `.json` filter) and `fs::rename`. | [Plan 008](../../../../specs/008-publications-terminal-and-durability/plan.md) |
| **Missing `created_at` on `event_tags` & `(pubkey, created_at)` index** | `crates/event-store/sqlite/src/lib.rs:32-40`; `records.rs:163-181, 606-634` | Tag (`#h`, `#t`, `#e`, `#p`) and author-only queries scan all matching rows and sort via `TEMP B-TREE`. Add `created_at` to `event_tags` PK (`(name, value, created_at, event_seq) WITHOUT ROWID`), add `events_author_time(pubkey, created_at)`, and extend `EXPLAIN QUERY PLAN` tests (`docs/specs/event-store.md:1002-1003`, `48452/transcript^186, ^217`). | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |
| **N+1 `latest()` queries in `EventStore::query`** | `crates/fava-event-store/src/lib.rs:419-433`; `sqlite/src/lib.rs:143-175, 320-334` | Every distinct coordinate in a result acquires `pending.lock()` + `reader.lock()` and runs an autocommit `SELECT` outside `records::read`'s WAL snapshot (up to 500 queries per profile/article backfill). Batch lookups in one `latest_many` query/transaction. | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |
| **`fava-event-store-memory` LRU admits duplicate replaceable versions** | `crates/event-store/memory/src/lib.rs:14-30, 164`; `fava-event-store/src/lib.rs:463-472`; `README.md:60` | `Key::Record` and `Key::Coordinate` share one `LruCache`, and `read()` promotes only `Key::Record`. Once `Key::Coordinate` evicts, `state.latest.is_none_or(...)` admits multiple versions of the same coordinate. Deduplicate by coordinate (newest `EventRank` first) and update `fava-event-store/README.md:60`. | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |
| **`EventStore::versions` skips `.identifier()`** | `crates/fava-event-store/src/lib.rs:512-519`; `fava-primitives/src/lib.rs:69` | Loads every event of `(author, kind)` and filters by `coordinate` in Rust. Chain `.identifier(&coordinate.identifier)` when `is_addressable(coordinate.kind) && !coordinate.identifier.is_empty()` (preserving omitted-`d` empty-identifier events). | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |
| **`deletion_targets` lacks replaceable `a`-tag normalization & kind filter** | `crates/fava-events/src/lib.rs:446-466`; `fava-primitives/src/{lib.rs:58-72, coordinate.rs:52-63}` | `["a", "0:<pk>:foo"]` writes an unreachable cutoff row (`Event::coordinate()` forces `identifier = ""` on replaceable kinds) and `["a", "1:<pk>:foo"]` writes bogus rows into `coordinates`. Filter to replaceable (clearing `identifier`) and addressable kinds. | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |
| **SQLite operational hygiene & cold NIP-40 expiry** | `sqlite/src/lib.rs:41-45, 95, 101-133, 237-245, 336-342, 689-698`; `records.rs:261-281, 296-304`; `fava-event-store/{src/lib.rs:395-413, README.md:10, 61-62}` | (1) Set `PRAGMA busy_timeout` on `connection` and `reader`. (2) Delete by `event_seq` in `records::remove` instead of hydrating full `Event`. (3) Memoize/intern `RelayUrl::parse` in `hydrate()`. (4) Nullable `expires_at` + partial index `WHERE expires_at IS NOT NULL` for cold NIP-40 sweeps (`event-store.md:1004-1014` A49). (5) Bound `deleted_ids` RAM (`48267/transcript^542`) **while keeping an in-memory negative fast-path** (`AtomicBool` / small Bloom filter) so `ordinary_deletion_check_does_not_acquire_the_database_connection` (`sqlite/src/lib.rs:689-698`; [Verification #20](../verification.md)) never locks `connection`/`reader`. (6) Remove stale *"and diagnostics"* / *"counted"* lines in `fava-event-store/README.md:10, 61-62` (`EventStoreStatus` deleted in `3daa4fca`). | [Plan 010](../../../../specs/010-event-store-indexes-and-consistency/plan.md) |

> **Deferred:** Burst write batching stays deferred per `docs/specs/event-store.md:975-985` (A51) until burst saturation is observed.  
> **False positive rejected ([Verification #16](../verification.md)):** Do **NOT** evict terminal records in `fava-publications-store-memory` — retention is intentional and doctested in `crates/publications-store/memory/README.md:11-12, 46-49`.

## Rejected / Superseded

| Mechanism in `nmp-store` | Why Rejected in `fava2` |
|---|---|
| Monolithic 26-table `redb` store (events + publish queue + semantic edits) | Decoupled into `fava-event-store-*` and `fava-publications-store-*` (`boundaries.md:41-43, 269-271`, `1127/transcript^8`). |
| Hand-rolled 64-shard LSM postings & binary event arena (3,274 LOC) | Superseded by SQLite B-tree indexes + WAL (`1153/transcript^3834`, `1187/transcript^380`). |
| Inode sidecar locking (857 LOC), 18 fault-injection hooks, persistence-error recovery | Cache is disposable (`event-store.md:107-132, 339, 646`, `9060/transcript^82`). |
| `SCHEMA_VERSION = 28` & schema-refusal machinery | Banned until real release (`1220/transcript^7999`, `event-store.md:170-176, 238`). |
| Durable coverage intervals & claim-based `gc()` | Moved to in-memory `Checks` LRU in `fava-subscriptions` (`1165/transcript^349-367`, `event-store.md:271-276, 658`). |
| 2,745-LOC semantic-edit tables & provisional kind-5 suppression stash | Rejected (`boundaries.md:255, 481`); keeping replaced rows makes `stop()` trivial (`events.md:1199-1226` A48–A49). |
| Per-relay `seen_at`, `EventCursor`, `VerifiedSignature` store type, NIP-50 `search`, hard-deleting replaced rows | Rejected (`events.md:1019-1028`, `48858/transcript^512`, `event-store.md:575, 622`, `48267/transcript^384`). |

## Where `fava2` Wins

- **Strict SRP:** `fava-events` owns Nostr semantics; `fava-event-store` owns async write overlay & pending visibility; backends implement 6 methods (`StoreBackend`) or 2 methods (`PublicationStore`).
- **Pluggable backends:** Swappable SQLite / memory / JSON stores with UniFFI projection (`nmp-store` deleted its trait and memory backend).
- **SQLite WAL + dedicated reader + `seq INTEGER PRIMARY KEY`:** Concurrent non-blocking reads, 39.2% smaller DB, `WITHOUT ROWID` auxiliary tables.
- **Native `Option<Signature>` & clean provenance:** Zero sentinel-signature hacks; `intended_relays` stays in memory and only admits unpublished events to their actual intended relays (fixing `nmp-store`'s `visible_under_pin` leak across unrelated relays).
