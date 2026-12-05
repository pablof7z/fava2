# fava-event-store-memory

An in-memory `fava_event_store::StoreBackend` that keeps events, coordinate state and
author-qualified deletion markers in one configurable LRU. Clones share the same retained entries.

## Open a cache

Construct `MemoryStoreBackend::new(NonZeroUsize)` (or `MemoryStoreBackend::unbounded()` for an
unbounded in-memory store) and wrap it in `EventStore` for read-visible writes and final query
selection.

```rust
# use std::num::NonZeroUsize;
# use fava_event_store::{EventCache, EventStore};
# use fava_event_store_memory::MemoryStoreBackend;
# use fava_primitives::FilterSnapshot;
let backend = MemoryStoreBackend::new(NonZeroUsize::new(1_000).unwrap());
let cache = EventStore::new(backend);
assert!(cache.query(&[FilterSnapshot::new()], None).unwrap().is_empty());
```

## Retention and reads

Events, coordinate state and deletion markers have separate keys, and each retained entry counts
against the same capacity. Eviction forgets that entry. Removing an event leaves separately
retained coordinate state and deletion markers intact.

Reads honour each filter's `limit` as its newest matches, and matching reads update event recency. Named-ID reads, `latest` and `is_deleted` use direct keys;
metadata reads access only the requested coordinate or author-qualified marker.
