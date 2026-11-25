# Tasks for explicit deletion instructions

**Input** [Spec](spec.md), [plan](plan.md), [research](research.md), [data model](data-model.md)
and [Rust contract](contracts/deletion-markers.md).

## Phase 1 — Setup

The existing Rust and Bazel workspace supplies the required infrastructure.

## Phase 2 — Foundation

- [x] T001 [P] Record the resolved deletion contract as numbered assumptions in `docs/specs/events.md` and `docs/specs/event-store.md`. Reconcile `docs/specs/boundaries.md` and the READMEs at `crates/fava-event-model/README.md`, `crates/fava-events/README.md`, `crates/fava-event-store/README.md` and `crates/event-store/sqlite/README.md`.
- [x] T002 [P] Define [`EventChange.mark_deleted`](data-model.md#shared-values) alongside [`EventChange.deletes`](data-model.md#shared-values) and retain the shared [`DeletionTarget::Id.id` and `DeletionTarget::Id.author`](data-model.md#shared-values) and [`DeletionTarget::Coordinate.coordinate` and `DeletionTarget::Coordinate.before`](data-model.md#shared-values) fields in `crates/fava-event-model/src/lib.rs`. Remove the exported deletion parser as its implementation moves to `fava-events`.

## Phase 3 — US1 (P1) — Apply resolved marks and unmarks

**Goal** Apply the worker’s resolved deletion instructions before and after physical persistence.

**Independent validation** At the worker, verify same-author removal and rejection, cutoff handling
and retention of a confirmed deletion. At the storage boundary, verify pending order, explicit
marker precedence and stop semantics with both adapters. See the [validation guide](quickstart.md).

- [x] T003 [P] [US1] Parse deletion tags privately in `crates/fava-events/src/lib.rs`. Use the resolved targets for held-row removal and marker additions, and supply explicit unmarks for an eligible stop. Update local cache doubles and cover coordinate admission and retention after a relay confirms the deletion.
- [x] T004 [P] [US1] Carry [`Stop.unmark`](data-model.md#shared-values) through both storage traits and the ordered queue in `crates/fava-event-store/src/lib.rs`. Submit marker-only changes and use supplied markers for pending insertion and completion.
- [x] T005 [P] [US1] Apply supplied marks and unmarks under the existing lock in `crates/event-store/memory/src/lib.rs`. Adapt the local fixtures and check that empty supplied markers ignore deletion tags, an equal cutoff clears, a different cutoff survives and overlapping marks retain the accepted behavior.
- [x] T006 [P] [US1] Apply supplied marks and unmarks in the existing transaction in `crates/event-store/sqlite/src/lib.rs`. Update the exact-ID index after commit. Adapt the local fixtures, check explicit marker precedence and conditional undo, and verify the resulting marker state on reopen.
- [x] T007 [P] [US1] Update the gated backend in `crates/fava-event-store/tests/support/mod.rs` and cover marker-only changes and ordered mark → stop → mark in `crates/fava-event-store/tests/read_visible.rs`, including a pending unmark masking a persisted marker and older completion preserving a newer mark.
- [x] T008 [P] [US1] Update the cache wrappers and fixtures in `crates/fava/tests/scoped_sdk.rs`, `crates/fava-delivery-bench/src/main.rs`, `crates/fava-observations/src/tests/ingestion.rs`, `crates/fava-observations/src/tests/observations.rs` and `crates/fava-observations/src/tests/support.rs`. Consume supplied markers in the scoped SDK backend, forward unmarks where applicable and keep observation changes driven by resolved event IDs.

## Phase 4 — Integration

- [x] T009 Check every shipping deletion parser call belongs to `crates/fava-events/src/lib.rs`, reconcile remaining `EventChange` literals and trait callers, and run the focused validation in `specs/003-fava-event-deletion-markers/quickstart.md`.
- [x] T010 Remove the reported deletion finding and its references in `guidelines-audit/README.md`, `guidelines-audit/architecture/README.md`, `guidelines-audit/architecture/coverage/storage.md`, `guidelines-audit/events-and-reading/README.md` and `specs/003-fava-event-deletion-markers/spec.md`. Keep the separate relay visibility finding.

## Dependencies and parallel work

- Establish T002’s shared type and agree on the [stop signature](contracts/deletion-markers.md#stop).
  Draft T001 in parallel with the shared model.
- Implement US1 across disjoint files. For example, T003–T004 form the worker and pending-cache
  group, T005–T006 form the backend group, and T007–T008 adapt the test and caller surfaces.
  Run their checks after the code for both traits and their implementations is present.
- Complete T009 after the code, documentation and fixture updates. All of US1 is the smallest
  independently useful delivery because writes and stops share the marker state.
