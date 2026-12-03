# Implementation Plan: Restore `fava-router-hints`

- **Branch**: `007-restore-router-hints`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Restore the fourth built-in router crate `fava-router-hints` at `crates/routers/hints` (`RelayHints::build() -> PreparedRouter`, reading `FavaEvents` from `RouterContext::events()`). On route open, `RelayHints` extracts explicit tag relay hints (`e`/`a`, plus `E`/`A` on `KIND_COMMENT` `1111`) and performs one infallible `FavaEvents::query` for referenced event IDs (`ids`, `#e`, `#q`, `#E` on reads; `e` and `KIND_COMMENT` `E` on publications), emitting confirmed provenance relays and tag hints with empty `covers`, `finished: true`, and `changes() -> None`. Introduces zero `Fava` ownership cycles and zero changes to `fava-routing`.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crate path & name | `crates/routers/hints` (`fava-router-hints` / `fava_router_hints`) |
| Normal dependencies | `fava`, `fava-events`, `fava-event-model`, `fava-primitives`, `fava-routing` (optional `fava-uniffi`, `uniffi` behind `feature = "uniffi"`) — all existing workspace dependencies |
| Dev dependencies | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-publications-store-json`, `fava-relay`, `fava-relay-pools`, `fava-router-fallback`, `fava-test-support`, `fava-transport-mock`, `tokio` |
| Dependency on other plans | Builds on Plan `006-outbox-router-correctness`'s `RouterContext` (`ctx.events()`) |
| Validation | Unit tests, `Fava` + `MockTransport` + `FallbackRouter` integration tests, SQLite/Memory cache provenance tests, rustdoc tests (`tools/bazelw test //crates/routers/hints:...`), full workspace build (`tools/bazelw build //...`), and `cargo test -p fava-router-hints` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly restores user-mandated behavior (`17539/transcript^3190`, `18915/transcript^857`, `docs/specs/routing.md` A12/A26/A27/A39) already specified in the repo, and reuses `FavaEvents` via `RouterContext::events()` per the 2026-12-03 clarification. Leaves NIP-19 `nevent`/`naddr`/`nprofile` read hints as a separate follow-up per `docs/specs/routing.md`. |
| II. One Owner per Concern | `fava-router-hints` owns tag relay-hint extraction and referenced cached-event provenance routing only. It reads `FavaEvents` via `RouterContext::events()` (never `Fava`), never opens relay connections, never tracks pending intentions, and leaves author/recipient coverage to `fava-router-outbox` and `fava-router-fallback`. |
| III. One Way to Do a Thing | Follows the single `PreparedRouter` builder pattern (`RelayHints::build()`) matching `AppRouter::build`, `OutboxRouter::builder(...).build()`, and `FallbackRouter::build` (A34, A35, A39), and queries the existing `FavaEvents::query` contract with zero router-only lookup trait. |
| IV. Build the Smallest Sound Design | ~110 lines of production Rust, zero new external crates, zero changes to `fava-routing`, zero background tasks, zero polling, zero `AnyEventCache` plumbing, and zero ownership cycles. |
| V. Prefer Clean Breaks to Technical Debt | Built cleanly on `fava-primitives`, `RouterContext::events()`, and infallible `FavaEvents::query` with zero legacy `nostr` crate types or `Source::Local` shims. |

All five constitution principles pass.

## Project Structure

### New Crate (`crates/routers/hints`)

- `crates/routers/hints/Cargo.toml` — package `fava-router-hints`, normal deps (`fava`, `fava-events`, `fava-event-model`, `fava-primitives`, `fava-routing`), optional `uniffi` feature (`dep:uniffi`, `dep:fava-uniffi`, `fava/uniffi`), and dev-deps.
- `crates/routers/hints/BUILD.bazel` — `rust_library` (`:lib`, `crate_name = "fava_router_hints"`), `rust_doc_test` (`:doc`), `rust_test` (`:tests`), matching `crates/routers/app/BUILD.bazel` and `crates/routers/fallback/BUILD.bazel`.
- `crates/routers/hints/README.md` — concise owner statement, read/publication routing rules, `Fava::builder` doctest example, and Swift projection note (included via `#![doc = include_str!("../README.md")]`).
- `crates/routers/hints/src/lib.rs` — `RelayHints`, `HintsWork`, `named_events`, publication tag hint/ID extraction, `#[cfg(feature = "uniffi")] mod uniffi;`, and unit/integration tests.
- `crates/routers/hints/src/uniffi.rs` — `#[fava_uniffi::export(name = "relayHints")]` returning `Arc<PreparedRouter>` (zero arguments).
- `crates/routers/hints/src/tests.rs` — focused test suite covering:
  1. Publication `e` and `a` explicit relay hints (ignoring malformed/empty hint cells).
  2. Publication `e` cache provenance lookup (including confirmed `EventWithRelays::relays` vs ignored pending `intended_relays`).
  3. NIP-22 `KIND_COMMENT` (`1111`) `E` and `A` relay hints and `E` cache provenance (and non-1111 ignoring uppercase `E`/`A`).
  4. Read `ids`, `#e`, `#q`, and `#E` cache provenance lookup (single and multi-filter reads; cache miss returning empty destinations with `finished: true`).
  5. Open-time snapshot immutability (`changes()` is `None`; later relay arrivals affect only subsequently opened routes).
  6. Superseded replaceable parent provenance preserved on `ids` lookup.
  7. Independence from `Fava` read scope (`admitted_relays = None`).
  8. Composition with `Fava::builder` and `FallbackRouter` (empty `covers` does not silence `FallbackRouter` on publications/author reads; seen-event `#e` read carries the filter; dropping `Fava` drops cleanly with zero cycle).

### Workspace & Documentation Updates

- `Cargo.toml` — add `"crates/routers/hints"` to `[workspace].members` and `fava-router-hints = { path = "crates/routers/hints" }` to `[workspace.dependencies]`.
- `Cargo.lock` — refresh lockfile so Bazel's `crate.from_cargo` indexes `fava-router-hints`.
- `docs/specs/routing.md` — mark A12 (`FavaEvents::query`, no `event_references`, NIP-22 `E`/`A`/`#E`), A32 (`crates/routers/hints`), A34/A39 (`RelayHints::build()`), and the Built-in routers table built.
- `docs/specs/boundaries.md` — update the existing `fava-router-hints` row to list `fava` (for `PreparedRouter` / `RouterContext`), `fava-events`, `fava-event-model`, `fava-primitives`, and `fava-routing`.
