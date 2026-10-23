# fava-event-store-sqlite

SQLite storage for event records and supplied coordinate and deletion metadata. It implements
`fava_event_store::StoreBackend` with indexed queries and transactional additive writes.

Events are stored as parsed fields with binary IDs, public keys and signatures, and their full
ordered tags as one JSON column. An internal integer sequence number identifies each event in the
indexes, searchable tag rows and relay associations, so the 32-byte ID is stored once. Only
single-letter tags are indexed, by name and first value, as NIP-01 filters match. Each event–relay
association stores its relay URL and optional observation time independently of the event.

## Open a cache

`SqliteStoreBackend::open(path)` opens or creates the database. Clones share its connection and
exact author-qualified deletion index. Wrap the backend in `EventStore` for the logical cache:

```rust
# use std::sync::Arc;
# use fava_event_store::EventStore;
# use fava_event_store_sqlite::SqliteStoreBackend;
# let path = ":memory:";
let backend = SqliteStoreBackend::open(path)?;
let cache = Arc::new(EventStore::new(backend));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Write event contributions

`StoreBackend::write(&CacheWrite)` commits the supplied records, coordinate ranks, deletion targets
and explicit removals in one transaction. It returns after that transaction completes.

The first arrival inserts an event's immutable fields and tags. A later arrival with the same ID
can add its missing signature and relay associations. Observed relay times advance to the latest
supplied time; an intended destination (`None`) preserves an already observed time. The event's
`created_at` remains unchanged.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_event_store::{CacheWrite, StoreBackend};
# use fava_event_store_sqlite::SqliteStoreBackend;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl, Timestamp};
# let backend = SqliteStoreBackend::open(":memory:")?;
# let event: Event = EventBuilder::new(Kind::TextNote, "hello").finalize(&Keys::generate())?.into();
# let event = Arc::new(event);
# let relay = RelayUrl::parse("wss://relay.example")?;
let record = EventRecord::new(
    Arc::clone(&event),
    [(relay, Some(Timestamp::from_secs(42)))].into(),
);
backend.write(&CacheWrite {
    records: vec![record],
    ..Default::default()
})?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Read records

`StoreBackend::read(filters)` returns records matching any supplied filter, ordered by event ID. IDs, authors, kinds,
inclusive `since`/`until` bounds and single-letter tag conditions select candidates through SQLite
indexes. Values within one field are alternatives; different fields and tag names must all match.
The returned records include their full ordered tags and accumulated relay associations.

Reads return every matching record, leaving result limits to the caller. Empty IDs, authors or
kinds leave that field unconstrained; an empty tag-value set matches nothing.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_event_store::{CacheWrite, StoreBackend};
# use fava_event_store_sqlite::SqliteStoreBackend;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let backend = SqliteStoreBackend::open(":memory:")?;
# let event: Event = EventBuilder::new(Kind::TextNote, "hello").finalize(&Keys::generate())?.into();
# let id = event.id;
# backend.write(&CacheWrite { records: vec![EventRecord::new(Arc::new(event), Default::default())], ..Default::default() })?;
for record in backend.read(&[Filter::new().id(id)])? {
    println!("{}: {}", record.id(), record.event().content);
}
assert!(backend.contains(&id)?);
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Read retained metadata

`latest(coordinate)` returns the supplied winner rank and deletion cutoff, or an empty
`CoordinateState` for an unknown coordinate. `is_deleted(id, author)` checks an exact marker in the
index loaded when the database opens. These reads preserve the caller's resolved decisions across
reopening the database.

Explicit event removal deletes its fields, tags, tag index rows and relay associations while retaining coordinate
state and author-qualified deletion markers.
