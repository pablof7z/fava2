# Implementation plan for explicit deletion instructions

- **Branch** `003-fava-event-deletion-markers`
- **Date** 2026-11-25
- **Input** [Feature specification](spec.md)

## Summary

`fava-events` resolves deletion tags once per accepted deletion or eligible stop.
`EventChange` carries marker additions beside the IDs to remove now. The existing stop
operation receives marker removals. The pending cache and both backends apply those values.

## Technical context

| Area | Plan |
|---|---|
| Language and build | Rust 1.99.1 and Bazel via `tools/bazelw` |
| Dependencies | Existing `fava-primitives`, `fava-event-model` and storage dependencies |
| Storage | Existing memory LRU and SQLite tables and exact-deletion index |
| Target | Rust library and in-repository callers |
| Performance | Decode once per worker operation. Use existing targeted lookups and indexed pending state. |
| Validation | Existing worker, pending-cache, backend and caller suites. See the [quickstart](quickstart.md). |

## Constitution check

| Principle | Before research and after design |
|---|---|
| Human decisions govern behavior | Keep same-author deletion, late arrivals, and the accepted stop behavior. Treat field names and signatures as design assumptions. |
| One owner per concern | `fava-events` owns request interpretation. `fava-event-store` owns pending visibility. Each backend owns physical writes. |
| One way to do a thing | Keep `EventChange` as the single write and observer message. Use the existing stop operation for undo. |
| Smallest sound design | Reuse `DeletionTarget` and existing storage keys. Keep cutoff updates and cutoff equality checks in the storage mutation. |
| Clean breaks | Move the parser into `fava-events`, remove all storage parser calls, and update all trait implementations and change literals together. |

The design passes all five checks.

## Project structure

- [Research](research.md), [data model](data-model.md), [Rust contract](contracts/deletion-markers.md),
  and [validation guide](quickstart.md) are the Phase 0 and Phase 1 artifacts.
- [`fava-event-model`](../../crates/fava-event-model/) holds the shared values. [`fava-events`](../../crates/fava-events/)
  produces marker instructions for accepted arrivals and eligible stops.
- [`fava-event-store`](../../crates/fava-event-store/) carries the same instructions through pending
  insertion, queue dispatch and completion. [`fava-event-store-memory`](../../crates/event-store/memory/)
  and [`fava-event-store-sqlite`](../../crates/event-store/sqlite/) apply them.

## Implementation shape

1. Record the proposed interface as a numbered assumption in the canonical
   [`fava-events` spec](../../docs/specs/events.md) and [`fava-event-store` spec](../../docs/specs/event-store.md)
   when implementing. Replace the old description of storage deriving deletion markers.
2. Add `mark_deleted` to `EventChange` and move `deletion_targets` into `fava-events`.
   Use the same parsed targets for the marker list and the held-event checks.
3. Add `unmark` to both storage stop traits and the queued stop. Use the supplied marker lists
   for pending state, pending completion, and the backend writes. Admit marker-only changes.
4. Update trait implementations and fixtures in `fava`, `fava-events`, `fava-event-store`,
   `fava-observations` and `fava-delivery-bench`. Update affected crate READMEs. Run the [validation guide](quickstart.md).
