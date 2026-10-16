# fava-event-store-sqlite

A production `StoreBackend` (`fava-event-store`'s contract) over SQLite. One `SqliteStoreBackend`
holds the records table plus the deletion and coordinate support facts a cache read needs; it makes
no usefulness, replacement or visibility decision of its own — it stores and returns exactly what it
is given, and what it is asked for.

## Opening a database

```rust
use fava_event_store_sqlite::SqliteStoreBackend;

let backend = SqliteStoreBackend::open(":memory:").unwrap();
```

`open(path)` creates the file (or opens it) and applies the current schema; opening the same path
again is safe and idempotent — there is no separate schema version or migration. `SqliteStoreBackend`
is a cheap `Clone`: every clone shares the same connection, behind the same mutex, not a copy of it.
There is one connection, not a pool: every read and every write serializes through that one mutex —
two clones cannot read concurrently any more than one clone reading twice at once could.

## Writing and reading records

`write`, `read`, `count` and `contains` behave exactly as `StoreBackend` specifies: `write` persists
full `EventRecord`s, `read` returns every stored record matching any of the given filters — newest
`created_at` first, ties broken by ascending id, with no `limit` applied (a backend never enforces
one; combining sources and applying each filter's `limit` is `fava-events`' job) — and
`count`/`contains` report on what the table currently holds.

```rust
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_event_store::StoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, Timestamp};

fn note(keys: &Keys, created_at: u64, content: &str) -> EventRecord {
    let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, content)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(keys)
        .unwrap();
    EventRecord::new(Arc::new(Event::from(signed)), Default::default())
}

let backend = SqliteStoreBackend::open(":memory:").unwrap();
let keys = Keys::generate();
let older = note(&keys, 1, "first");
let newer = note(&keys, 2, "second");

backend.write(&[older.clone(), newer.clone()]).unwrap();

assert_eq!(backend.count().unwrap(), 2);
assert!(backend.contains(&newer.id()).unwrap());
assert_eq!(
    backend.read(&[Filter::new().kind(Kind::TextNote)]).unwrap(),
    vec![newer.clone(), older.clone()], // newest created_at first
);

backend.remove(&std::collections::BTreeSet::from([older.id()])).unwrap();
assert_eq!(backend.count().unwrap(), 1);
```

## Writing a known id merges, never overwrites, physical facts

Writing a record whose id is already held does not replace it outright: the signed body wins over
an unsigned one (never the reverse), and the two relay maps are combined, each relay's later
observed timestamp winning. This lets an unsigned local record and the same event arriving signed
from a relay converge into one row without either write losing information.

```rust
use std::collections::BTreeMap;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_event_store::StoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, RelayUrl, Timestamp};

let keys = Keys::generate();
let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hi")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&keys)
    .unwrap();
let id = signed.id;
let unsigned_event = Event { sig: None, ..Event::from(signed.clone()) };
let local = RelayUrl::parse("wss://local.example").unwrap();
let unsigned_record = EventRecord::new(
    Arc::new(unsigned_event),
    BTreeMap::from([(local.clone(), None)]), // intended, not yet observed anywhere
);

let observed_at = Timestamp::from_secs(5);
let relay = RelayUrl::parse("wss://relay.example").unwrap();
let signed_record = EventRecord::new(
    Arc::new(Event::from(signed)),
    BTreeMap::from([(relay.clone(), Some(observed_at))]),
);

let backend = SqliteStoreBackend::open(":memory:").unwrap();
backend.write(std::slice::from_ref(&unsigned_record)).unwrap();
backend.write(std::slice::from_ref(&signed_record)).unwrap();

let stored = backend.read(&[Filter::new().id(id)]).unwrap().pop().unwrap();
assert!(stored.event().sig.is_some()); // the signed body won
assert_eq!(stored.relays().get(&local), Some(&None)); // the first write's relay fact survived
assert_eq!(stored.relays().get(&relay), Some(&Some(observed_at))); // the second write's did too
```

## Support facts outlive a removed record

`read_named` resolves bodies/relay facts for `names.ids`, every deletion event the backend holds,
and the newest event per coordinate in `names.addresses`. Deletion and coordinate facts are kept
even after the record row they came from is physically `remove`d — `remove` only deletes the
current-record row; it does not forget what that record most recently told the cache about
deletions or replaceable/addressable coordinates. This is what lets a cache serve those facts to a
caller like `fava-events` after it has already told the backend to retire the superseded rows.

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord, Names};
use fava_event_store::StoreBackend;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Kind, Tag, Timestamp};

fn event(keys: &Keys, kind: Kind, created_at: u64, tags: impl IntoIterator<Item = Tag>) -> Event {
    EventBuilder::new(kind, "")
        .tags(tags)
        .custom_created_at(Timestamp::from_secs(created_at))
        .finalize(keys)
        .unwrap()
        .into()
}

fn record(event: Event) -> EventRecord {
    EventRecord::new(Arc::new(event), Default::default())
}

let backend = SqliteStoreBackend::open(":memory:").unwrap();
let keys = Keys::generate();
let old = record(event(&keys, Kind::Metadata, 1, [])); // replaceable coordinate, superseded
let new = record(event(&keys, Kind::Metadata, 2, [])); // same coordinate, the winner
let deletion = record(event(&keys, Kind::EventDeletion, 3, [Tag::event(old.id())]));
let coordinate = old.event().coordinate().unwrap();

backend.write(&[old.clone(), new.clone(), deletion.clone()]).unwrap();
backend.remove(&BTreeSet::from([old.id(), new.id(), deletion.id()])).unwrap(); // retire every current row

let support = backend
    .read_named(&Names { ids: BTreeSet::new(), addresses: BTreeSet::from([coordinate.clone()]) })
    .unwrap();

assert_eq!(support.deletions, vec![Arc::clone(deletion.event())]); // the deletion fact survived removal
assert_eq!(support.newest.get(&coordinate), Some(new.event())); // so did the coordinate's winner
```

## Composing with `fava-event-store`

`SqliteStoreBackend` is an ordinary `StoreBackend`; wrap it in `fava_event_store::EventStore` to get
the asynchronous-write cache runtime `fava-events` expects (see that crate's own README for the
runtime's own contract — only the backend is this crate's concern). `EventStore::persist` only
enqueues a write for a detached background thread; it has no flush, join or completion receipt, so
proving a write landed means writing through a retained backend clone directly instead — synchronous,
and visible at once through any other clone, since every clone shares the one connection.

```rust
use std::sync::Arc;

use fava_event_model::{Event, EventRecord, Source};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, Timestamp};

let keys = Keys::generate();
let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&keys)
    .unwrap();
let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());

let backend = SqliteStoreBackend::open(":memory:").unwrap();
let physical = backend.clone(); // shares the same connection as the one the store wraps
let store = EventStore::new(backend);
let filter = Filter::new().kind(Kind::TextNote);

store.persist(vec![record.clone()], Default::default()); // enqueued; returns before the writer sees it

physical.write(std::slice::from_ref(&record)).unwrap(); // synchronous: lands on the shared connection now
assert_eq!(store.select(&[filter]), vec![record]);
```

## Errors

Every `StoreBackend` method returns `Result<_, SqliteStoreError>`: `Sqlite(rusqlite::Error)` for the
database itself and `Json(serde_json::Error)` for the record encoding, both kept as `source()`. There
is no recovery machinery; a physical failure is reported to the caller as-is — it is `fava-event-store`'s
`EventStore` runtime that turns a failure into a status counter instead of an error (see that crate's
README).

```rust
use fava_event_store_sqlite::SqliteStoreBackend;

// a parent directory that does not exist: SQLite cannot create the file there.
let opened = SqliteStoreBackend::open("/nonexistent-fava-sqlite-readme-example/db.sqlite");
assert!(opened.is_err());
```
