# fava-event-store

The required logical event cache and its physical backend contract.

- `EventCache::read(filters) -> CacheRead` supplies matching records and supporting facts.
- `EventCache::read_facts(lookup) -> EventFacts` resolves named bodies and relationship facts.
- `EventCache::write(CacheWrite)` makes accepted input readable without waiting for disk.
- `CacheWrite` carries full records, explicitly supplied `EventFacts`, and deletion/expiry
  removals. Supersession updates a coordinate fact; it does not mandate physical body removal.

`EventStore<B>` implements the logical cache over a `StoreBackend`. One cache-owned pending queue
overlays unflushed input on backend reads; one writer applies the submitted records/facts and
then removals. No flush receipt, retry protocol or Events-side mirror exists. Reads are synchronous.
Physical errors increment `EventStoreStatus` counters; reads return empty cache data on errors.
`EventStore`'s own `write` drops any record whose kind is ephemeral from the batch first; this is
that implementation's choice, not a promise the `EventCache` trait itself makes. If nothing is
left afterward — no record, no fact, no removal — the call is a complete no-op: nothing is queued
and no backend is called. A batch that still carries facts or removals proceeds normally, so a
backend never sees, stores, or needs its own code for an ephemeral record.

`StoreBackend` supplies `write(records, facts)`, `read(filters)`, `read_facts(lookup)`,
`count`, `contains` and `remove`. Reads ignore filter limits. Backends store supplied
relationship facts instead of choosing coordinate winners from body-write order. A backend owns
its retention and storage behavior. `EventStore` does not proxy physical count.

`fava-event-store-sqlite` supplies SQLite storage. `fava-event-store-memory` supplies one
configurable LRU, including records and their facts. Every stored kind uses the same logical
read path; an ephemeral record is never stored, so it never reaches either backend. Disk
persistence is not required for logical visibility.

Dropping the final sender lets the detached writer drain accepted input and exit. No API promises
that an unflushed write survives process exit. The cache's failure counters are its error surface.

The gated integration test holds the physical writer before its first write and verifies that
both the record and its relationship facts are already readable.

```rust
use std::sync::Arc;
use fava_event_model::{EventFacts, EventLookup, EventRecord};
use fava_event_store::{CacheWrite, EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind};

let signed = EventBuilder::new(Kind::Metadata, r#"{"name":"alice"}"#)
    .finalize(&Keys::generate()).unwrap();
let record = EventRecord::new(Arc::new(signed.into()), Default::default());
let coordinate = record.event().coordinate().unwrap();
let mut facts = EventFacts::default();
facts.latest_versions.insert(coordinate.clone(), record.event().clone());
// Seed a physical backend to model records from an earlier app run.
let backend = SqliteStoreBackend::open(":memory:").unwrap();
backend.write(std::slice::from_ref(&record), &facts).unwrap();
let cache = EventStore::new(backend);
assert_eq!(cache.read(&[Filter::new().id(record.id())]).records, vec![record.clone()]);
let found = cache.read_facts(&EventLookup {
    ids: [record.id()].into(),
    coordinates: [coordinate.clone()].into(),
});
assert_eq!(found.latest_versions[&coordinate].id, record.id());
// Events supplies subsequent changes without waiting for the writer.
cache.write(CacheWrite {
    records: vec![record],
    facts,
    ..Default::default()
});
```
