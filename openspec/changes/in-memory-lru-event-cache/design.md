## Context

See [proposal.md](proposal.md) for motivation. The current adapter seam is the six physical operations of `StoreBackend`; `EventStore<B>` already supplies cache reads and queued writes. SQLite retains support after removing record rows. This adapter instead derives support solely from its retained LRU entries, as the user's correction requires.

## Goals / Non-Goals

**Goal:** one bounded event-record LRU usable through the existing cache runtime.

**Non-goals:** an unbounded mode, separate support stores, indexes, or changes to SQLite and Events.

## Decisions

### `fava-event-store-memory`

- A1. Proposed constructor: `MemoryStoreBackend::new(capacity: NonZeroUsize) -> Self`. Capacity counts records. The positive value feeds the LRU constructor directly; no default or alternate mode.
- A2. Retained storage is `Arc<Mutex<LruCache<EventId, EventRecord>>>`, using the `lru` crate. Clones share that one LRU. This uses an existing LRU implementation rather than adding ordering machinery.
- A3. Implement the current `StoreBackend` without extending it. Physical operations use `Infallible` as their error type; the adapter performs no IO. `write` follows input order, merging a known id's signed body and relay facts as SQLite's current physical write does. A new id can evict the least recently used entry. `remove` drops the entire named entry.
- A4. `read` scans retained entries with `fava_event_model::matches_filter`, returns each match once in newest-created-at/lowest-id order, and leaves filter limits to Events, matching the current backend seam. `read_named` derives named bodies, relay maps, deletion events and requested coordinate support only from retained entries. Use existing event-model ordering helpers for coordinate support; add no visibility reducer or historical state.
- A5. Successful writes, reads of returned records, named reads of contributing records, and successful `contains` checks promote those entries. Misses, candidate scans, `count`, and `remove` do not promote entries. For both `read` and `read_named`, contributing entries are promoted once each in newest-created-at/lowest-id order, independent of the named result's map/vector layout. `count` reports the LRU's current entry count.

```rust
use std::num::NonZeroUsize;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;

let backend = MemoryStoreBackend::new(NonZeroUsize::new(100).unwrap());
let cache = EventStore::new(backend);
```

The retained entries are the whole adapter. Temporary result collections used by the existing contract are ordinary read results, not additional retained caches.

## Risks / Trade-offs

- Forgotten deletion or coordinate entries no longer provide support → test complete forgetting explicitly; do not reproduce SQLite's permanent support retention.
- Filter and named reads scan up to the configured capacity → accept the bounded scan for tests and experiments; do not add indexes.
- Entry count does not bound bytes per event → describe capacity as a record count.

## Migration Plan

Add the adapter and its workspace registration. Existing adapters and callers keep their interfaces. Consumers choose it by wrapping the backend in the existing `EventStore::new`.
