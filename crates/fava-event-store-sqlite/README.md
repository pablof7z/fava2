# fava-event-store-sqlite

SQLite storage for event records and supplied coordinate and deletion metadata. It implements
`fava_event_store::StoreBackend` with indexed queries and transactional additive writes.

Events are stored as parsed fields with binary IDs, public keys and signatures, and their full
ordered tags as one JSON column. An internal integer sequence number identifies each event in the
indexes, searchable tag rows and relay associations, so the 32-byte ID is stored once. Only
single-letter tags are indexed, by name and first value, as NIP-01 filters match. Each event–relay
association stores only its relay URL, independently of the event.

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

`StoreBackend::write(&EventChange)` stores the change's event, sets the coordinate pointer
`pointer(change)`, marks the deletion targets of the event and hard-deletes `change.deletes`, in
one transaction. It returns after that transaction completes. `StoreBackend::stop(stopped,
restored)` hard-deletes an event that was never published, removes the markers of its deletion
targets and moves its coordinate's pointer to `restored` (or clears it) only if the pointer names
`stopped`.

The first arrival inserts an event's immutable fields and tags. A later arrival with the same ID
can add its missing signature and relays. `event_relays` holds one row per relay that accepted or
showed the event: no time, and no row for an intended relay. The event's `created_at` remains
unchanged.

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventChange, EventWithRelays};
# use fava_event_store::StoreBackend;
# use fava_event_store_sqlite::SqliteStoreBackend;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, RelayUrl};
# let backend = SqliteStoreBackend::open(":memory:")?;
# let event: Event = EventBuilder::new(Kind::TextNote, "hello").finalize(&Keys::generate())?.into();
# let event = Arc::new(event);
# let relay = RelayUrl::parse("wss://relay.example")?;
let record = EventWithRelays {
    event: Arc::clone(&event),
    relays: [relay].into(),
};
backend.write(&EventChange {
    event: Some(record),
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
# use fava_event_model::{Event, EventChange, EventWithRelays};
# use fava_event_store::StoreBackend;
# use fava_event_store_sqlite::SqliteStoreBackend;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let backend = SqliteStoreBackend::open(":memory:")?;
# let event: Event = EventBuilder::new(Kind::TextNote, "hello").finalize(&Keys::generate())?.into();
# let id = event.id;
# backend.write(&EventChange { event: Some(EventWithRelays { event: Arc::new(event), relays: Default::default() }), ..Default::default() })?;
for record in backend.read(&[Filter::new().id(id)])? {
    println!("{}: {}", record.id(), record.event.content);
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
