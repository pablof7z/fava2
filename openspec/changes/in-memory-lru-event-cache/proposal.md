## Why

Tests and experiments need a disposable events cache with configurable capacity. The user requested an in-memory adapter and clarified: “no, it only has an LRU, stop expanding the fucking scope! KISSS!”

## What Changes

- Add an in-memory physical cache adapter whose entire retained state is one configurable LRU of event records.
- Eviction and removal forget the complete entry, including its relay facts and any deletion or coordinate support obtainable from it.
- Compose it through the existing `StoreBackend` and `EventStore<B>` contracts.

## Capabilities

### New Capabilities

- `memory-event-cache`: Configurable, disposable event-record storage in one LRU.

### Modified Capabilities

None. This adapter's finite retention differs from SQLite's retained support; it does not change SQLite or event selection.

## Impact

### `fava-event-store-memory` (proposed crate)

Owns the LRU and implements `StoreBackend`'s physical `write`, `read`, `read_named`, `count`, `contains` and `remove`. It consumes `EventRecord`, `Names`, `Supporting` and shared filter matching from `fava-event-model`.

A1. Proposed public constructor:

```rust
let backend = MemoryStoreBackend::new(NonZeroUsize::new(100).unwrap());
let cache = EventStore::new(backend);
```

The capacity is an entry count. One shared LRU is used by cloned handles. Writes insert or update entries; reads expose retained records; capacity pressure evicts the least recently used entry. No separate retained support state or unbounded mode is added. Cargo/build registration and a focused adapter example are included; existing owners keep their contracts.
