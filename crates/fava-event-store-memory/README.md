# fava-event-store-memory

One configurable LRU of full event records and supplied relationship facts. Clones share that LRU.
Reading matching or named bodies refreshes their recency. Eviction forgets the entry completely;
there is no unbounded fact store. A retired body may leave its supplied fact in the same entry,
counting against the same capacity.

Construct `MemoryStoreBackend::new(NonZeroUsize)` and wrap it in `fava_event_store::EventStore`.
Every kind, including ephemeral records, uses the same LRU.
