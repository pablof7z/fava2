# fava-event-store-sqlite

SQLite storage for event records and supplied coordinate and deletion metadata. It implements
`fava_event_store::StoreBackend` with indexed queries and transactional additive writes.

Indexed event fields and single-letter tag values select matching events. Relay associations
are stored separately, so another relay's acceptance adds an association rather than rewriting
the event. Writes retain the event's full ordered tags and fixed `created_at`.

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

Use that cache's `query` for pending visibility, current-version selection, result limits (500 when a filter has none),
expiry and relay admission.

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
# use fava_event_model::{EventChange, EventWithRelays};
# use fava_event_builder::{Draft, EventBuilder};
# use fava_primitives::{KIND_TEXT_NOTE, RelayUrl};
# use fava_event_store::StoreBackend;
# use fava_event_store_sqlite::SqliteStoreBackend;
# use fava_test_support::TestAccount;
# let backend = SqliteStoreBackend::open(":memory:")?;
# let author = TestAccount::new("author").public_key();
# let event = Arc::new(EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello").finalize(author).unwrap());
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

`StoreBackend::read(filters)` reads physical records matching any supplied filter. A filter with a
`limit` reads only its newest matches: `ORDER BY created_at DESC, seq DESC LIMIT ?`, which
the `created_at` indexes serve without a sort when the filter fixes one kind (or author and kind)
or only bounds time. Without a limit every match is read. IDs, authors, kinds,
inclusive `since`/`until` bounds and single-letter tag conditions select candidates through SQLite
indexes. Values within one field are alternatives; different fields and tag names must all match.
The returned records include their full ordered tags and accumulated relay associations.

Reads return every matching stored version up to each filter's limit, leaving version selection,
expiry and relay admission to the logical cache, which may return fewer events than the limit. Empty IDs, authors or
kinds leave that field unconstrained; an empty tag-value set matches nothing.

```rust
# use std::sync::Arc;
# use fava_event_model::{EventChange, EventWithRelays};
# use fava_event_builder::{Draft, EventBuilder};
# use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
# use fava_event_store::StoreBackend;
# use fava_event_store_sqlite::SqliteStoreBackend;
# use fava_test_support::TestAccount;
# let backend = SqliteStoreBackend::open(":memory:")?;
# let author = TestAccount::new("author").public_key();
# let event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello").finalize(author).unwrap();
# let id = event.id;
# backend.write(&EventChange { event: Some(EventWithRelays { event: Arc::new(event), relays: Default::default() }), ..Default::default() })?;
for record in backend.read(&[FilterSnapshot::new().id(id)])? {
    println!("{}: {}", record.id(), record.event.content);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Read retained metadata

`latest(coordinate)` returns the supplied winner rank and deletion cutoff, or an empty
`CoordinateState` for an unknown coordinate. `is_deleted(id, author)` checks an exact marker in the
index loaded when the database opens. These reads preserve the caller's resolved decisions across
reopening the database.

Explicit event removal deletes its fields, tags, tag index rows and relay associations while retaining coordinate
state and author-qualified deletion markers.

## Swift

With the `uniffi` feature `sqliteEventStore(path:)` opens the database as the event cache, an
`AnyEventCache`: `EventStore::new(SqliteStoreBackend::open(path)?)`. See
[Swift bindings](../../../docs/specs/swift-bindings.md).
