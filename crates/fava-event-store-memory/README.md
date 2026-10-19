# fava-event-store-memory

One configurable LRU of full event records and supplied relationship facts. Clones share that LRU.
Reading matching or named bodies refreshes their recency. Eviction forgets the entry completely;
there is no unbounded fact store. A retired body may leave its supplied fact in the same entry,
counting against the same capacity.

Construct `MemoryStoreBackend::new(NonZeroUsize)` and wrap it in `fava_event_store::EventStore`.
Every kind uses the same LRU; `fava_event_store::EventStore::write` drops an ephemeral record
before it ever reaches this backend.

```rust
use std::num::NonZeroUsize;
use std::sync::Arc;
use fava_event_model::EventRecord;
use fava_event_store::StoreBackend;
use fava_event_store_memory::MemoryStoreBackend;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

let keys = Keys::generate();
let note = |at: u64| {
    let event = EventBuilder::new(Kind::TextNote, at.to_string())
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(&keys).unwrap();
    EventRecord::new(Arc::new(event.into()), Default::default())
};
let first = note(1);
let second = note(2);
let third = note(3);
let backend = MemoryStoreBackend::new(NonZeroUsize::new(2).unwrap());
backend.write(&[first.clone(), second.clone()], &Default::default()).unwrap();
// Reading first makes second the least recently used entry.
assert_eq!(backend.read(&[Filter::new().id(first.id())]).unwrap(), vec![first.clone()]);
backend.write(&[third.clone()], &Default::default()).unwrap();
assert!(backend.contains(&first.id()).unwrap());
assert!(!backend.contains(&second.id()).unwrap());
assert!(backend.contains(&third.id()).unwrap());
```
