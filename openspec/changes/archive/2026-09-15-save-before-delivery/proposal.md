## Why

On master (`ef6e1f5`), accepting one event copies the whole event cache and rebuilds every index under one lock (`crates/fava-events/src/lib.rs:357-378`, `:1143`, `:1500`). At 50,000 stored events a new event takes 83 ms in memory and 190 ms in redb, and one busy writer stalled watch creation for up to 1.8 s. Research: `~/.agents/home/claude/research/fava2/subscription-multiplexing/relay-event-to-observers/`.

`event-cache-stores` adds indexed stores whose `save` applies the Nostr rules. `fava-events` still keeps its own snapshot, rules, clock and lock on top of them.

The user's model: `fava-events` decides at arrival whether an event is worth ingesting, has the store save it, and streams it to observers. It holds no event bodies, no clock and no lock, and it never asks the store what a save did.

## What Changes

- **Store contract** (`fava-event-store`): add `has_event_id(id)`, exact. `save`, `query` and `count` are unchanged.
- **Stores:** each store implements `has_event_id` with a bounded LRU of recent id → expiration in front of an id lookup. An expired event counts as not held. The old `fava_events::EventStore` implementations at the memory and redb crate roots are deleted, along with `RedbEventStoreError`, `with_change_limit` and redb's `events-state` table. The `cache` modules become the crate roots.
- **BREAKING** `fava-events` becomes `Events<S: fava_event_store::EventStore>`, with only `new`, `accept`, `watch` and `shutdown`. `Events::accept(Delivery)`:
  - **held copy:** `save`, which records the source;
  - **replaceable or addressable:** compare with the best known version of its coordinate, taken from a bounded LRU of `(created_at, id)` or from a store query. An event that is not newer is ignored. A newer one is verified, saved and streamed, together with `Removed` for the version it replaced, sent to the watches that could match the old version;
  - **deletion (kind 5):** verify, find its same-author targets with a store query, save, stream it, then stream `Removed` for each target to the watches whose filters match that target;
  - **other events:** verify, save, stream;
  - **ephemeral events:** verify, deduplicate with a bounded set of recent ids, stream, never save.
- **BREAKING** watches: `Events::watch(filters)` returns the watch and its opening matches, and the watch keeps only its filters and undrained changes. `Watch::current`, `Watch::refilter` and `Watch::changes` are removed. A subscription whose filters change opens a new watch.
- **BREAKING** removed from `fava-events`:
  - `Revision`, `EventCoordinate`, the old `EventRecord`, `EventsSnapshot`, `EventChange`, `ChangesSince`;
  - `EventStoreMutation`, `EventStoreDecision`, `EventStoreTransactionError`, the old `EventStore` trait;
  - `EventStoreCodecError`, `encode_events_snapshot`, `decode_events_snapshot`;
  - `AcceptanceError`, `ExpiryRecoveryError`, `EventsCondition`;
  - the clock definitions and re-exports, and `memory_error_is_uninhabited`;
  - `Events::{with_clock, now, current, subscribe_changes, condition, subscribe_condition, changes_since, recover_expiry}`.
- **BREAKING** the clock parameter goes from everything that only carried it for `Events`:
  - `Publications`, `Publication`, `Fava`, `ActingAs`, `WriteAt`;
  - `Subscriptions::new`, `RelayContext::with_events*`, `Outbox`, `RelayHints`;
  - the `fava-follows` and `fava-simple-groups` functions.

  `Publications` stamps `created_at` with `Timestamp::now()`, and `Publications::with_clock` is removed.
- **BREAKING** other callers:
  - `Fava::accept` is removed; an app with a local event publishes it. `Fava::events()` is removed: routers read events only through `fava.subscribe`. `Fava` becomes `Clone` so routers keep it, and dropping it no longer shuts it down: apps call `fava.shutdown()`;
  - `fava-relay` accepts `Delivery { source: Source::Relay(url) }`, and `EventAcceptance::Indeterminate` is removed;
  - `fava-subscriptions` keeps only the newest stored version per coordinate, yields the removal of a displaced version itself, passes ephemeral events to `next()` readers only, and `Match::Signed` carries the `EventRecord`, so `Match::sources()` gives its sources;
  - `fava-router-outbox` reads relay lists from a `fava.subscribe` snapshot, replacing its own watch and newest-list bookkeeping;
  - `fava-router-hints` reads referenced events' sources from `fava.subscribe` instead of `Events::watch`;
  - `Publications` drops its `Events` wake;
  - the `events-lifecycle` example is deleted, since its steps are the `event-ingest` scenarios.

## Capabilities

### New Capabilities

- `event-ingest`:
  - held copies go to the store unverified;
  - only events that will be ingested are verified;
  - an event not newer than its coordinate's best known version is ignored;
  - deletions stream their targets' removals;
  - ephemeral events are delivered and never stored.

### Modified Capabilities

- `event-cache` (added by `event-cache-stores`): a store says exactly whether it holds an event.
- `event-subscriptions`: watches belong to `fava-events` and open with their matches and no gap; an event expiring no longer produces a removal.

## Impact

- **Crates:**
  - `fava-event-store` and the three stores;
  - `fava-events`, `fava-relay` (`context.rs`), `fava-subscriptions` (`Core::sync`), `fava-publications`, `fava-accounts` tests;
  - `fava-router-outbox`, `fava-router-hints`, `fava`, `fava-follows`, `fava-simple-groups`.
- **Callers found by grep:**
  - every `Events::new`/`with_clock` call: `git grep -n -E "Events::(new|with_clock)" -- crates examples`;
  - every clock-carrying generic: `git grep -n -E "(Fava|Publications|Publication|ActingAs|WriteAt|Outbox|RelayHints)<[^>]*C[,>]" -- crates examples`;
  - the old trait's implementation in `crates/fava/tests/shutdown_release.rs`;
  - the `fava-events` tests `owner_transition_*.rs`.
- **Examples and docs:**
  - `events-lifecycle` is deleted, with its Bazel target and workspace member;
  - `publish-as-account`, `replaceable-update`, `relay-query-routing-explorer`, `relay-auth`, `reactive-feed` and `simple-groups` read relay sources from `Match::sources()` instead of `fava.events()`, revisions and `occurrences()`;
  - READMEs of `fava`, `fava-events`, `fava-publications`, the stores and the examples;
  - `docs/architecture/events.md`, `persistence.md`, `API.md`;
  - the pad `fava2/fava-events-crate-relationships`.
- **Order:** `event-cache-stores` (with its coordinate-reading fix) → `relay-subscription-sharing` (removes `seen_on`) → this change → `event-ingest-matching` → `scoped-operations`. `event-ingest-matching` still describes an earlier plan (a `save` that returns `Vec<bool>`, `Fava::watch`/`query`/`count`) and must be revised before it starts.
