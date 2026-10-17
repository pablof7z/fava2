# fava-event-store

The cache contract every physical storage engine implements (`StoreBackend`), the contract
`fava-events` composes a cache through (`EventCache`), and the one runtime fava2 ships that bridges
them (`EventStore<B>`). This crate holds no physical storage itself; `fava-event-store-sqlite`
provides the production engine, used throughout this README's runtime examples.

## Contracts

### `StoreBackend` — implement this to add a storage engine

```text
trait StoreBackend {
    type Error: Error + Send + Sync + 'static;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error>;
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error>;
    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error>;
    fn count(&self) -> Result<u64, Self::Error>;
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error>;
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error>;
}
```

A `StoreBackend` stores and returns physical facts only: it makes no usefulness, replacement,
deletion, visibility or trust decision of its own. `write` persists full `EventRecord`s as given;
`read` returns every stored record matching any of `filters`, ignoring any filter's `limit` — that
is `fava-events`' job, applied once every source (cache included) has been combined, never a
backend's. `read_named` resolves the bodies and relay facts for `names.ids`, every deletion event
the backend holds, and — for each coordinate in `names.addresses` — whichever event it was last
told is that coordinate's current fact. A backend does not recompute a "newest" itself by comparing
`created_at`: it only remembers whatever its caller (ordinarily `fava-events`, which owns
replacement and tie-breaking) most recently directed it to keep via `write`. `count`/`contains` are
physical bookkeeping over whatever the backend currently retains; `remove` retires current record
rows, but a backend must still answer `read_named` correctly afterward — forgetting a deletion fact
or a coordinate's last-directed fact once the record row that produced it is gone would let a
deleted or already-superseded event resurrect if it ever arrived again, which is exactly what
`remove`-ing the superseded row while keeping the fact is relied on to prevent. How a backend
physically represents that retained state is its own choice; this contract neither mandates a
layout for it nor any particular retention-limit or eviction policy.

### `EventCache` — what `Events` asks of a cache

```text
trait EventCache: Source {
    fn read(&self, filters: &[Filter]) -> CacheRead;
    fn persist(&self, records: Vec<EventRecord>, retired: BTreeSet<EventId>);
}

struct CacheRead {
    records: Vec<EventRecord>,
    support: Supporting,
}
```

`EventCache` extends `Source` (`select`/`support`, from `fava-event-model`), so a cache is also an
ordinary read-only source. `read` is the cache's one complete contribution to a selection:
candidate records plus the support facts for them, as a single `CacheRead`. `persist` queues
`fava-events`' already-decided records and retirements for physical storage; it does not report
whether or when they land. The shared `EventStore` runtime excludes ephemeral writes while keeping
all retirements, including when no records remain.

### `EventStore<B>` — the concrete runtime

`EventStore<B>` is the cache runtime fava2 ships: one physical backend, plus a background writer
thread and failure counters, generic over any `B: StoreBackend + Clone + Send + Sync + 'static`.

- `EventStore::new(backend)` spawns the writer thread and returns a handle.
- As a `Source`, `select`/`support` read the backend directly and synchronously; a failed read
  returns empty data and bumps `status().read_failures` — never an error.
- As an `EventCache`, `read` combines one candidate read with one support read into a `CacheRead`;
  if either physical call fails, the whole contribution is empty (see Using it). The support call
  always asks with `names.ids` empty: candidate bodies and relay facts already came from the
  candidate read, so support only needs to supply what candidates cannot — deletion facts and the
  last-directed coordinate fact for the candidates' own coordinates.
- `persist` removes ephemeral-kind records (20000–29999), signed or unsigned, before enqueueing.
  It keeps all submitted retired ids unchanged; an ephemeral-only batch still executes removals.
  Reads return existing backend records unchanged. It enqueues over an unbounded channel, so it
  never blocks waiting for room or for the
  write to land: the call does not *wait* for the write to apply, but it also makes no promise that
  it returns *before* the write applies — the writer thread may already have applied it concurrently
  by the time `persist` returns. A dedicated, detached writer thread (spawned by `EventStore::new`,
  with no join handle kept) applies `write` then `remove`, in submission order, off the caller's
  path; a failed write skips that command's `remove` too. Dropping every clone of the `EventStore`
  drops every clone of the channel's sender, and once that count reaches zero the writer finishes
  draining whatever was already queued, then exits — with no signal back to any caller that the
  drain finished, and no guarantee a queued-but-not-yet-applied write survives the process exiting
  first.
- `status()` returns `EventStoreStatus { read_failures, write_failures }`, the only visibility into
  physical failures this crate gives; no query, selection or observation surfaces one.
- `count` is deliberately not proxied: it is each backend's own operation, not runtime work.
- `EventStore<B>` is a cheap `Clone` when `B` is: the backend, the writer's channel sender and the
  failure counters are all shared, not duplicated — and because `B: Clone` is required, sharing the
  backend itself depends on that clone sharing physical storage too (see Using it).

## Using it

### Implement a physical backend

A `StoreBackend` only needs to store and return what it is given: current record rows in one place,
and the deletion/coordinate facts those records produce in another, since the facts must outlive a
`remove` of their record. This one keeps both in a shared, lockable state so clones share storage —
the same shape `fava-event-store-sqlite` uses:

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use fava_event_model::{Event, EventRecord, Names, Supporting, matches_filter};
use fava_event_store::StoreBackend;
use nostr::prelude::{Coordinate, EventId, Filter, Kind};

#[derive(Default)]
struct MemoryState {
    records: BTreeMap<EventId, EventRecord>,
    deletions: BTreeMap<EventId, Arc<Event>>,
    coordinate_facts: BTreeMap<Coordinate, Arc<Event>>,
}

#[derive(Clone, Default)]
struct MemoryBackend(Arc<Mutex<MemoryState>>);

impl StoreBackend for MemoryBackend {
    type Error = Infallible;

    fn write(&self, records: &[EventRecord]) -> Result<(), Infallible> {
        let mut state = self.0.lock().unwrap();
        for record in records {
            let event = record.event();
            if event.kind == Kind::EventDeletion {
                state.deletions.insert(event.id, Arc::clone(event));
            }
            if let Some(coordinate) = event.coordinate() {
                // whatever the caller directs most recently wins; never recomputed from scratch
                state.coordinate_facts.insert(coordinate, Arc::clone(event));
            }
            state.records.insert(record.id(), record.clone());
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
        let state = self.0.lock().unwrap();
        let mut matched: Vec<_> = state
            .records
            .values()
            .filter(|record| filters.iter().any(|filter| matches_filter(record.event(), filter)))
            .cloned()
            .collect();
        matched.sort_by(|left, right| {
            right.event().created_at.cmp(&left.event().created_at).then(left.id().cmp(&right.id()))
        });
        Ok(matched)
    }

    fn read_named(&self, names: &Names) -> Result<Supporting, Infallible> {
        let state = self.0.lock().unwrap();
        let mut support = Supporting::default();
        for id in &names.ids {
            if let Some(record) = state.records.get(id) {
                support.events.insert(*id, Arc::clone(record.event()));
                support.relays.insert(*id, record.relays().clone());
            }
        }
        support.deletions = state.deletions.values().cloned().collect();
        for address in &names.addresses {
            if let Some(event) = state.coordinate_facts.get(address) {
                support.newest.insert(address.clone(), Arc::clone(event));
            }
        }
        Ok(support)
    }

    fn count(&self) -> Result<u64, Infallible> {
        Ok(self.0.lock().unwrap().records.len() as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Infallible> {
        Ok(self.0.lock().unwrap().records.contains_key(id))
    }

    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Infallible> {
        let mut state = self.0.lock().unwrap();
        for id in ids {
            state.records.remove(id); // only the current-record row; deletion/coordinate facts outlive it
        }
        Ok(())
    }
}

# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Tag, Timestamp};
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

let backend = MemoryBackend::default();
let keys = Keys::generate();

// Ordinary write/read/count/contains/remove, on a plain non-addressable note.
let note = record(event(&keys, Kind::TextNote, 1, []));
backend.write(std::slice::from_ref(&note)).unwrap();
assert!(backend.contains(&note.id()).unwrap());
assert_eq!(backend.count().unwrap(), 1);
assert_eq!(backend.read(&[Filter::new().kind(Kind::TextNote)]).unwrap(), vec![note.clone()]);
backend.remove(&BTreeSet::from([note.id()])).unwrap();
assert!(!backend.contains(&note.id()).unwrap());

// Deletion and coordinate facts survive `remove`, because they live outside the `records` map.
let old = record(event(&keys, Kind::Metadata, 1, [])); // replaceable coordinate, superseded
let new = record(event(&keys, Kind::Metadata, 2, [])); // same coordinate, the one last directed
let deletion = record(event(&keys, Kind::EventDeletion, 3, [Tag::event(old.id())]));
let coordinate = old.event().coordinate().unwrap();

backend.write(&[old.clone(), new.clone(), deletion.clone()]).unwrap();
assert_eq!(backend.count().unwrap(), 3);

backend.remove(&BTreeSet::from([old.id(), new.id(), deletion.id()])).unwrap(); // retire every current row

let support = backend
    .read_named(&Names { ids: BTreeSet::new(), addresses: BTreeSet::from([coordinate.clone()]) })
    .unwrap();
assert_eq!(support.deletions, vec![Arc::clone(deletion.event())]); // retained past removal
assert_eq!(support.newest.get(&coordinate), Some(new.event())); // the last-directed fact, not recomputed
```

### Compose the runtime over a real backend, and prove a queued write actually applies

`EventStore::new` takes ownership of a backend and exposes it as an ordinary read-only `Source`
and, through `EventCache`, as what `fava-events` composes a cache from. `fava-event-store-sqlite`'s
`SqliteStoreBackend` is the real, production `StoreBackend`; wrapping it here is the same thing
`fava-events` does.

`persist` gives no flush, join or completion receipt (see Contracts), so proving a queued write
actually reaches physical storage — rather than just showing the call compiles — needs a way to
notice the real write happening without polling or guessing at timing. The backend below is a
thin, test-only delegate: every physical method forwards unchanged to a real `SqliteStoreBackend`;
`write` additionally signals a channel once the real, physical write call has returned. Waiting on
that channel blocks until the actual write happened — not until some elapsed time has passed.

```rust
use std::collections::BTreeSet;
use std::sync::mpsc;
use std::sync::Arc;

use fava_event_model::{Event, EventRecord, Names, Source, Supporting};
use fava_event_store::{EventCache, EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Timestamp};

#[derive(Clone)]
struct ObservedWrites {
    inner: SqliteStoreBackend,
    applied: mpsc::Sender<()>,
}

impl StoreBackend for ObservedWrites {
    type Error = <SqliteStoreBackend as StoreBackend>::Error;

    fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
        self.inner.write(records)?; // the real, physical write — not stubbed
        let _ = self.applied.send(()); // signaled only once that write actually returned
        Ok(())
    }
    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        self.inner.read(filters)
    }
    fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error> {
        self.inner.read_named(names)
    }
    fn count(&self) -> Result<u64, Self::Error> {
        self.inner.count()
    }
    fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
        self.inner.contains(id)
    }
    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
        self.inner.remove(ids)
    }
}

let keys = Keys::generate();
let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&keys)
    .unwrap();
let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());

let (applied_tx, applied_rx) = mpsc::channel();
let backend = ObservedWrites { inner: SqliteStoreBackend::open(":memory:").unwrap(), applied: applied_tx };
let store = EventStore::new(backend);
let filter = Filter::new().kind(Kind::TextNote);

assert!(store.select(&[filter.clone()]).is_empty());

store.persist(vec![record.clone()], BTreeSet::new()); // enqueued: does not wait for the write to apply

applied_rx.recv().unwrap(); // blocks until the real write actually ran — no polling, no fixed timeout
assert_eq!(store.select(&[filter]), vec![record]); // the queued write really reached real SQLite
```

### Read one complete cache contribution

`EventCache::read` asks for support with the candidates' own coordinates, never their ids: a
candidate's body and relay facts are already in hand from the candidate read itself.

```rust
use std::sync::Arc;

use fava_event_model::{Event, EventRecord};
use fava_event_store::{EventCache, StoreBackend};
use fava_event_store::EventStore;
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, Timestamp};

let keys = Keys::generate();
let note: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&keys)
    .unwrap();
let note_record = EventRecord::new(Arc::new(Event::from(note)), Default::default());

let profile: nostr::prelude::Event = EventBuilder::new(Kind::Metadata, "{}")
    .custom_created_at(Timestamp::from_secs(2))
    .finalize(&keys)
    .unwrap();
let profile_record = EventRecord::new(Arc::new(Event::from(profile)), Default::default());
let coordinate = profile_record.event().coordinate().unwrap();

let backend = SqliteStoreBackend::open(":memory:").unwrap();
backend.write(&[note_record.clone(), profile_record.clone()]).unwrap();

let store = EventStore::new(backend);
let read = store.read(&[Filter::new().kind(Kind::TextNote), Filter::new().kind(Kind::Metadata)]);

assert_eq!(read.records.len(), 2);
assert!(read.records.contains(&note_record));
assert!(read.records.contains(&profile_record));
assert!(read.support.events.is_empty()); // candidate bodies, never re-asked for by id
assert!(read.support.relays.is_empty());
assert!(read.support.deletions.is_empty()); // none written
assert_eq!(read.support.newest.get(&coordinate), Some(profile_record.event())); // candidates' own coordinate
```

### Surface physical failures without an error path

No `EventStore` method returns a `Result`. A failing backend instead contributes empty data and
only changes `status()`; a read whose candidate call succeeds but whose support call fails
discards the whole contribution, not just the missing support.

```rust
# use std::collections::BTreeSet;
# use fava_event_model::{EventRecord, Names, Source, Supporting};
# use fava_event_store::{CacheRead, EventCache, EventStore, EventStoreStatus, StoreBackend};
# use nostr::prelude::{EventId, Filter};
#[derive(Clone)]
struct FailingBackend;

impl StoreBackend for FailingBackend {
    type Error = std::io::Error;

    fn write(&self, _records: &[EventRecord]) -> Result<(), Self::Error> {
        Err(std::io::Error::other("physical failure"))
    }
    fn read(&self, _filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
        Err(std::io::Error::other("physical failure"))
    }
    fn read_named(&self, _names: &Names) -> Result<Supporting, Self::Error> {
        Err(std::io::Error::other("physical failure"))
    }
    fn count(&self) -> Result<u64, Self::Error> { Err(std::io::Error::other("physical failure")) }
    fn contains(&self, _id: &EventId) -> Result<bool, Self::Error> { Err(std::io::Error::other("physical failure")) }
    fn remove(&self, _ids: &BTreeSet<EventId>) -> Result<(), Self::Error> { Err(std::io::Error::other("physical failure")) }
}

let store = EventStore::new(FailingBackend);

assert!(store.select(&[Filter::new()]).is_empty());
assert_eq!(store.support(&Names::default()), Supporting::default());
assert_eq!(store.read(&[Filter::new()]), CacheRead::default()); // candidate read failed too
assert_eq!(
    store.status(),
    EventStoreStatus { read_failures: 3, write_failures: 0 },
);
```
