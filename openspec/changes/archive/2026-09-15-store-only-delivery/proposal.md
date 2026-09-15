# store-only-delivery

## Why

Events reach consumers only through the event cache. Today the `relay-access` spec has REQs yielding events directly to their callers — a second delivery path beside the store that exists for consumers that do not exist: no production code reads events from a REQ (subscriptions are replies-only; Outbox never reads its lookups). What remains on the direct path are tests, tools, and examples, which can read the cache. Keeping the path forces fava-relay to own delivery machinery — per-reader fan-out, kept events, joiner replay — that the store-first architecture already covers, and keeps a no-store `Injected` context alive that violates "a store is required".

## What Changes

- **BREAKING**: `relay.req()` yields **no events**. A REQ forwards every event the relay sends, in wire order, to the event cache, which processes each event as it sees fit — whether it is stored, visible, or discarded is the event cache's decision, specified by the event cache, not by the REQ. The REQ yields only `EOSE` and the relay's `CLOSED`. Consumers read events from the cache. This is the replies-only REQ (`ReqReply { Eose, Closed }`) for **every** caller, not only fava-subscriptions.
- Ingest processing decisions (validity, filter matching, dedup, supersession) move out of `relay-access` entirely: the relay tier attaches transport context (relay occurrence, the REQ's filters, search provenance) to each forwarded event and makes no processing decisions of its own. The cache-side rules are owned by the pending `event-ingest-matching` change.
- EOSE ordering guarantee preserved: a REQ yields `EOSE` only after every event the relay sent before it has been forwarded, so a cache reader misses nothing by reading before the EOSE.
- Growing/joining REQs: the relay is still asked only for uncovered values (REQ sharing unchanged); events a relay already sent are read from the cache, never re-yielded.
- **BREAKING**: search (NIP-50) results are forwarded to the event cache with their search provenance (this event answered this search on this relay) — including results a local text match would not select — and the search serves them from the cache by provenance, not by local matching. Direct search streaming is removed.
- fava-relay requires a store-backed context: the `Injected` no-store context variant is deleted; every forwarded event is handed to the cache. fava-relay makes no storage or matching decisions and never reads the store.
- Supersedes the *delivery* parts of pending `relay-subscription-sharing` (per-subscription delivery, kept events, joiner replay of kept events). Its REQ-sharing core — sharing by reference, pending-REQ debounce, never replacing a sent REQ, stale-reply dropping — survives and is the machinery this change builds on.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `relay-access`: two requirements change — *A REQ streams what the relay sends* (renamed: a REQ hands what the relay sends to the event cache, which processes it as it sees fit; the REQ yields only EOSE/Closed) and *Search asks the relay's NIP-50 search* (results forwarded with provenance and served from the cache). The *A growing REQ does not fetch again what the relay already sent* requirement is **removed** by `relay-subscription-sharing` (its REQ-count cap could only be met by merging sent REQs); this change does not touch it — the joiner-reads-the-cache behavior lives in the renamed REQ requirement's scenarios.

## Impact

- **`crates/fava-relay`**: `Req`/`ReqItem` becomes replies-only for all callers; `deliver`, kept-events, joiner-replay machinery deleted; `Injected` context variant deleted; pipeline passes search provenance to the store on accept.
- **`crates/fava-events`**: records which stored events answered which search (relay + text) on accept; serves the search's live view over that provenance set.
- **`crates/fava`**: the low-level test consumers of `relay.req()` events (e.g. `fava/src/lib.rs:564`) migrate to cache reads; `fava.subscribe` unchanged (already store-first).
- **`crates/fava-router-outbox`**, examples, tools, bdd/e2e harnesses: migrate to cache reads or replies-only REQs.
- **Coordination**: `relay-subscription-sharing` (pending) must be revised before apply — drop its kept-events and per-subscription-delivery sections; its sharing/debounce/no-replace/stale-reply sections are prerequisites of this change.