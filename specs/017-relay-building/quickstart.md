# Quickstart & Validation Guide: Composable Relay Building

**Feature**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05) | **Spec**: [spec.md](spec.md)

Runnable validation scenarios verifying the unified `fava-event-store` improvements, shared primitives, `fava-relay-server`, and `fixtures/local-relay` dogfooding end-to-end. See [contracts/primitives.md](contracts/primitives.md), [contracts/relay-server.md](contracts/relay-server.md), [contracts/local-relay-cli.md](contracts/local-relay-cli.md), and [data-model.md](data-model.md) for interface details.

---

## Prerequisites

- Rust toolchain pinned by `rust-toolchain.toml` (`1.99.1`, edition `2024`)
- Bazel (`tools/bazelw`) for full workspace, UniFFI, E2E, and REPL verification
- Implemented `017-relay-building` changes on the feature worktree

---

## Validation Scenario 1 — Shared Primitives, Unified Store & Rollback (`SC-001`, `SC-005`)

Verify bidirectional NIP-01 wire framing, `FilterSnapshot` deserialization, `FilterIndex` (with `specs/009`'s empty-filter fix), single-owner Nostr event rules (with `specs/010`'s deletion normalization), shared `resolve_deletions`, explicit `fava-events` verification trust (`accept` vs. `local_event_callback`), private `Worker.displaced` V1 rollback on `stop()`, hard-deleted replacements, `expires_at` BLOB backend filtering, `EventStore::flush()`, `MemoryStoreBackend::unbounded()`, and `Result` on storage reads & one-shot queries:

```bash
cargo test -p fava-primitives -p fava-event-model -p fava-event-store -p fava-event-store-sqlite -p fava-event-store-memory -p fava-events -p fava-observations -p fava-relay -p fava-publications -p fava-subscriptions -p fava-transport-mock -p fava-transport-websocket -p fava -p fava-blossom -p fava-simple-groups -p fava-feed -p fava-napplets
cargo test --features uniffi -p fava
```

**Expected outcomes**:
- Round-trip encode/decode passes for every `ClientMessage` and `RelayMessage`; malformed JSON, invalid hex, and empty `REQ` filters return typed `WireError`, while unknown non-`#` filter keys (such as `"search"`) are ignored (matching `Event::Deserialize`).
- `FavaEvents::accept` rejects invalid/unsigned events even when `relays` is empty; `FavaEvents::local_event_callback` accepts local client drafts explicitly.
- Replaced rows are physically absent from `fava-event-store-sqlite` and `fava-event-store-memory`; expired rows do not consume `limit` slots; `EventStore::flush()` drains queued writes cleanly.
- Cancelling an unconfirmed replaceable V2 in the same session restores confirmed V1 immediately; once any relay confirms V2, the V1 backup is dropped.
- `EventCache` read failures return `Err(CacheError)` on `FavaEvents::query`, `FavaObservations::query`, and `QueryBuilder::get`, while `FavaObservations::observe` / `SubscribeBuilder::start` stay infallible and degrade gracefully with zero Swift/UniFFI breakage.

---

## Validation Scenario 2 — `fava-relay-server` Conformance, Policies, NIP-11 & NIP-42 (`SC-001`, `SC-002`)

```bash
cargo test -p fava-relay-server
cargo test -p fava-relay-server --test bdd
```

**Expected outcomes**:
- `RelayServer::builder(Arc::new(EventStore::new(MemoryStoreBackend::unbounded())))` compiles and runs with zero dependency on `fava-publications`, `fava-routing`, `fava-relay-pools`, `fava-signer`, or `rusqlite`.
- Verified over loopback TCP/WebSocket:
  - Untrusted `EVENT` verification, accurate `OK` outcomes (`duplicate:`, `invalid:`, `blocked:`, `auth-required:`, `restricted:`, `error:`), hard-deleted replaceable/addressable superseding, NIP-09 `e`/`a` deletion (excluded from `ids` queries), backend-filtered NIP-40 expiration, ephemeral non-storage + live broadcast, and `flush()` on `RelayHandle::shutdown()`.
  - Gap-free `REQ` backfill up to per-filter `limit` (default `500`), mixed `limit: 0` handling, `REQ` replacement by `sub_id`, and `CLOSE` cleanup.
  - Custom `RelayPolicy` (`on_write` -> `OK false`, `on_req` -> `CLOSED`, `can_read_event` -> hidden from both backfill and live delivery).
  - NIP-11 HTTP `GET` (`Accept: application/nostr+json`) returns `200 OK`, `Content-Type: application/nostr+json`, and `Access-Control-Allow-Origin: *` on the same port as WebSocket upgrades (`404` when unconfigured).
  - Server NIP-42 `AUTH` challenge issuance, valid kind `22242` verification (signature, challenge, normalized relay URL, ±10m freshness window), multi-key per-connection auth context, and strict non-storage/non-broadcast of kind `22242`.

---

## Validation Scenario 3 — Slow-Peer Isolation & Bounded Memory (`SC-003`)

```bash
cargo test -p fava-relay-server --lib bounded_memory
cargo test -p fava-relay-server --test bdd -- --name "slow peer|bounded memory"
```

**Expected outcomes**:
- One peer stalling reads during continuous publishing does not block ingestion or healthy peers; the stalled peer disconnects cleanly when its bounded outbound queue fills.
- A long-lived subscription receiving 10,000+ regular and ephemeral events after `EOSE` retains zero delivered event IDs in memory.

---

## Validation Scenario 4 — Local Relay Dogfooding & `nostr-rs-relay` Removal (`SC-004`)

```bash
cargo test -p fava-local-relay
tools/bazelw test //crates/fava-relay-server/... //fixtures/local-relay/... //fixtures/e2e-support:ordinary-checks //examples/fava-repl:...
```

Confirm zero remaining external `nostr-rs-relay` or `@protobuf` references:

```bash
! rg -n "nostr-rs-relay|nostr_rs_relay_crates|@protobuf" MODULE.bazel BUILD.bazel fixtures/ examples/
```

---

## Validation Scenario 5 — Zero Client, UniFFI & BDD Regression (`SC-005`)

```bash
tools/bazelw test //crates/...
tools/bazelw build --//:uniffi //crates/...
cargo test --workspace --exclude e2e-support
```

**Expected outcomes**:
- All 34 per-crate BDD suites (existing 33 + new `fava-relay-server`), UniFFI builds, and all client unit/integration tests pass with zero Swift/UniFFI breakage.
