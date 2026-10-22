# fava-event-store-memory

One configurable LRU of event records and their associated fava-events-resolved metadata. Clones
share it; eviction forgets retained entries without creating an unbounded history store.
Construct `MemoryStoreBackend::new(NonZeroUsize)` and wrap it in `fava_event_store::EventStore`.

Records, coordinate state and author-qualified deletion markers have direct LRU keys. Each
retained entry counts against the same configured capacity. `latest` and `is_deleted` retrieve
only the requested metadata; they do not walk retained deletion events.

Removing an event leaves any separately retained coordinate state and deletion markers intact.
Matching reads update record recency;
named-ID reads and metadata reads use direct keys.
