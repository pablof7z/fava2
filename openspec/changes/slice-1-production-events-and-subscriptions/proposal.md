## Why

Fava2 currently has accepted production architecture and consumer examples but only a `hello, world` production target, no owner crates, and no runnable root test suite. The first implementation slice must turn accepted-event truth into a real, testable owner and expose that truth through the retained synchronous Subscription shape applications will keep using, without pulling later Accounts, Publications, Routing, or relay work into the foundation.

## What Changes

- Replace the placeholder-only project shape with Cargo and Bazel library/test entry points that compile the same production sources.
- Introduce the production Events owner with one verified event-ingress door, owner-local revisioned current state, wake-only change notification, replacement, addressable replacement, same-author deletion, expiry, relay occurrences, and the minimum ordered query indexes accepted in `docs/architecture/events.md`.
- Make one app-supplied `EventStore` mandatory at Events construction. Define only its coherent `read` door and atomic Events-decided `transact` door.
- Add the MVP `MemoryEventStore`: fresh and process-local, unbounded for accepted event facts, non-fallible at its operational interface, and independently bounded only for retained change descriptions.
- Introduce retained synchronous raw-event Subscriptions. A caller opens one handle, reads a complete current snapshot immediately, optionally waits on `changed()`, and rereads that same handle after committed Events changes.
- Support raw event filters and the accepted local result semantics of `ReadRelays::From` and `ReadRelays::OnlyFrom` over recorded occurrences. This slice creates no relay demand and assembles no Router.
- Add a runnable user-shaped lifecycle proof through ordinary Fava assembly: one retained handle observes verified acceptance, an occurrence-only change, replacement or deletion retraction, and clock-driven expiry without reopening or polling.

## Capabilities

### New Capabilities

- `event-store`: Required Events-owned storage contract and the MVP `MemoryEventStore` implementation semantics.
- `accepted-events`: Verified accepted-event ownership, lifecycle, revision, occurrence, index, and expiry behavior.
- `retained-subscriptions`: Synchronous retained raw-event handles whose complete current state tracks Events revisions without polling or missed changes.

### Modified Capabilities

None. This repository has no existing OpenSpec capability specifications.

## Impact

- Adds the initial `fava`, `fava-events`, `fava-event-store-memory`, and `fava-subscriptions` production/library boundaries, subject to the architecture's provisional crate-shape rule.
- Replaces the root placeholder binary as the only meaningful build surface with shared Cargo and Bazel targets, focused owner tests, and one runnable scenario.
- Establishes public construction and subscription APIs needed by later slices. Exact Rust spellings may follow implementation pressure, but owner boundaries, required-store construction, synchronous opening, retained handles, complete revisioned reads, and wake-only signals are fixed.
- Adds Nostr event parsing/verification dependencies only where required by Events. No database, WebSocket, signer, authentication, or routing dependency enters this slice.

## Scope and Exclusions

This slice ends at production accepted Events plus raw retained Subscriptions over their current state. It does not implement Accounts or signing; pending Publications or promotion overlap; typed protocol projections; current-account roots; correlated reactive values; semantic relay demand; Routing; Connections; wire `REQ`; durable Events; durable Publications; NIP-29 packages; Mosaico cutover; compatibility facades; polling; or fallback to old Fava. Illustrative examples that require those later capabilities remain architecture targets rather than false green proof.

## Migration and Rollback

There is no persisted Fava2 state or consumer dependency to migrate in this slice. `MemoryEventStore` intentionally starts empty after process restart. Before downstream adoption, rollback is reverting the new Fava2 library/build change to the placeholder baseline; no data conversion or dual-run path is needed. This slice must not edit, import, or delete old Fava or Mosaico stores.

## Acceptance Evidence

Completion requires both Cargo and Bazel to compile and test the same production sources, all focused lifecycle and race tests to pass under deterministic clocks, and the runnable retained-handle scenario to emit inspectable revisions and event ids through public APIs. The evidence record must distinguish build/test results from the scenario run and must not claim relay, restart retention, Publications, Mosaico, or full-MVP proof.
