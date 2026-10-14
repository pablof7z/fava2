## 1. In-memory adapter

- [ ] 1.1 Add `fava-event-store-memory`, its workspace/dependency registration and `MemoryStoreBackend::new` backed by one shared LRU; verify construction, clone sharing and a capacity-two eviction case in adapter tests.
- [ ] 1.2 Implement all six physical backend operations, same-id fact merging and the proposed successful-access recency policy; verify filter matching/order, named support, membership/count/removal, and complete forgetting of evicted deletion and coordinate entries in focused tests.

## 2. Existing runtime integration and usage

- [ ] 2.1 Exercise the adapter through the existing `EventStore<B>` runtime with records written and later read, without changing its interface; verify with a deterministic integration test that observes actual backend state after queued writes.
- [ ] 2.2 Add a compact crate README with an executable example showing configurable capacity and observable eviction; run its example and the appropriate repository build/test checks, and confirm the adapter retains no bookkeeping outside its LRU.
