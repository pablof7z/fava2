# fava-event-store

The cache contract every physical storage engine implements (`StoreBackend`), the contract
`fava-events` composes a cache through (`EventCache`), and the one runtime fava2 ships that bridges
them (`EventStore<B>`). This crate holds no physical storage itself; `fava-event-store-sqlite`
provides the production engine.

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
`read` returns every stored record matching any of `filters`; `read_named` resolves the bodies and
relay facts for `names.ids`, whatever deletion events it holds, and the newest known event per
coordinate in `names.addresses`; `count`/`contains`/`remove` are physical bookkeeping over whatever
the backend currently retains. What a backend keeps available after `remove` (for example, deletion
or coordinate facts outlasting the removed record row) is each engine's own retention choice, not
part of this contract — see `fava-event-store-sqlite`'s README for its own policy.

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
whether or when they land.

### `EventStore<B>` — the concrete runtime

`EventStore<B>` is the cache runtime fava2 ships: one physical backend, plus a background writer
thread and failure counters, generic over any `B: StoreBackend + Clone + Send + Sync + 'static`.

- `EventStore::new(backend)` spawns the writer thread and returns a handle.
- As a `Source`, `select`/`support` read the backend directly and synchronously; a failed read
  returns empty data and bumps `status().read_failures` — never an error.
- As an `EventCache`, `read` combines one candidate read with one support read into a `CacheRead`;
  if either physical call fails, the whole contribution is empty (see Using it). The support call
  always asks with `names.ids` empty: candidate bodies and relay facts already came from the
  candidate read, so support only needs to supply what candidates cannot — deletion facts and
  coordinate winners for the candidates' own coordinates.
- `persist` only enqueues; a dedicated thread applies `write` then `remove`, in submission order,
  off the caller's path. A failed write skips that command's `remove` too.
- `status()` returns `EventStoreStatus { read_failures, write_failures }`, the only visibility into
  physical failures this crate gives; no query, selection or observation surfaces one.
- `count` is deliberately not proxied: it is each backend's own operation, not runtime work.
- `EventStore<B>` is a cheap `Clone` when `B` is: the backend, the writer's channel sender and the
  failure counters are all shared, not duplicated.

## Using it

### Implement a physical backend

A `StoreBackend` only needs to store and return what it is given. This one keeps records in a
shared, lockable map so clones share state — the same shape `fava-event-store-sqlite` uses:

```rust
use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::{Arc, Mutex};

use fava_event_model::{EventRecord, Names, Supporting, matches_filter};
use fava_event_store::StoreBackend;
use nostr::prelude::{EventId, Filter, Kind};

#[derive(Clone, Default)]
struct MemoryBackend(Arc<Mutex<BTreeMap<EventId, EventRecord>>>);

impl StoreBackend for MemoryBackend {
    type Error = Infallible;

    fn write(&self, records: &[EventRecord]) -> Result<(), Infallible> {
        let mut held = self.0.lock().unwrap();
        for record in records {
            held.insert(record.id(), record.clone());
        }
        Ok(())
    }

    fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
        let held = self.0.lock().unwrap();
        let mut matched: Vec<_> = held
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
        let held = self.0.lock().unwrap();
        let mut support = Supporting::default();
        for id in &names.ids {
            if let Some(record) = held.get(id) {
                support.events.insert(*id, Arc::clone(record.event()));
                support.relays.insert(*id, record.relays().clone());
            }
        }
        for record in held.values().filter(|record| record.event().kind == Kind::EventDeletion) {
            support.deletions.push(Arc::clone(record.event()));
        }
        for address in &names.addresses {
            if let Some(newest) = held
                .values()
                .filter(|record| record.event().coordinate().as_ref() == Some(address))
                .max_by_key(|record| record.event().created_at)
            {
                support.newest.insert(address.clone(), Arc::clone(newest.event()));
            }
        }
        Ok(support)
    }

    fn count(&self) -> Result<u64, Infallible> {
        Ok(self.0.lock().unwrap().len() as u64)
    }

    fn contains(&self, id: &EventId) -> Result<bool, Infallible> {
        Ok(self.0.lock().unwrap().contains_key(id))
    }

    fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Infallible> {
        let mut held = self.0.lock().unwrap();
        for id in ids {
            held.remove(id);
        }
        Ok(())
    }
}

# use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, Timestamp};
# use fava_event_model::Event;
# let keys = Keys::generate();
# let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
#     .custom_created_at(Timestamp::from_secs(1))
#     .finalize(&keys)
#     .unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let backend = MemoryBackend::default();
backend.write(std::slice::from_ref(&record)).unwrap();

assert!(backend.contains(&record.id()).unwrap());
assert_eq!(backend.count().unwrap(), 1);
assert_eq!(backend.read(&[Filter::new().kind(Kind::TextNote)]).unwrap(), vec![record.clone()]);

backend.remove(&BTreeSet::from([record.id()])).unwrap();
assert!(!backend.contains(&record.id()).unwrap());
```

### Use the runtime as a `Source`

`EventStore::new` takes ownership of a backend and exposes it as an ordinary read-only `Source` —
the same contract `add_source` callers implement in `fava-events`.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::convert::Infallible;
# use std::sync::{Arc, Mutex};
# use fava_event_model::{Event, EventRecord, Names, Supporting, matches_filter};
# use fava_event_store::StoreBackend;
# use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Timestamp};
# #[derive(Clone, Default)]
# struct MemoryBackend(Arc<Mutex<BTreeMap<EventId, EventRecord>>>);
# impl StoreBackend for MemoryBackend {
#     type Error = Infallible;
#     fn write(&self, records: &[EventRecord]) -> Result<(), Infallible> {
#         let mut held = self.0.lock().unwrap();
#         for record in records { held.insert(record.id(), record.clone()); }
#         Ok(())
#     }
#     fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
#         let held = self.0.lock().unwrap();
#         Ok(held.values().filter(|r| filters.iter().any(|f| matches_filter(r.event(), f))).cloned().collect())
#     }
#     fn read_named(&self, _names: &Names) -> Result<Supporting, Infallible> { Ok(Supporting::default()) }
#     fn count(&self) -> Result<u64, Infallible> { Ok(self.0.lock().unwrap().len() as u64) }
#     fn contains(&self, id: &EventId) -> Result<bool, Infallible> { Ok(self.0.lock().unwrap().contains_key(id)) }
#     fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Infallible> {
#         let mut held = self.0.lock().unwrap();
#         for id in ids { held.remove(id); }
#         Ok(())
#     }
# }
use fava_event_model::Source;
use fava_event_store::EventStore;

# let keys = Keys::generate();
# let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
#     .custom_created_at(Timestamp::from_secs(1))
#     .finalize(&keys)
#     .unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let backend = MemoryBackend::default();
backend.write(std::slice::from_ref(&record)).unwrap();

let store = EventStore::new(backend);
assert_eq!(store.select(&[Filter::new().kind(Kind::TextNote)]), vec![record]);
```

### Queue writes and watch them land

`persist` only enqueues; the write happens on the background thread `EventStore::new` started, so a
caller that needs to observe it must read again until it shows up.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::convert::Infallible;
# use std::sync::{Arc, Mutex};
# use std::time::{Duration, Instant};
# use fava_event_model::{Event, EventRecord, Names, Source, Supporting, matches_filter};
# use fava_event_store::{EventCache, EventStore, StoreBackend};
# use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Timestamp};
# #[derive(Clone, Default)]
# struct MemoryBackend(Arc<Mutex<BTreeMap<EventId, EventRecord>>>);
# impl StoreBackend for MemoryBackend {
#     type Error = Infallible;
#     fn write(&self, records: &[EventRecord]) -> Result<(), Infallible> {
#         let mut held = self.0.lock().unwrap();
#         for record in records { held.insert(record.id(), record.clone()); }
#         Ok(())
#     }
#     fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
#         let held = self.0.lock().unwrap();
#         Ok(held.values().filter(|r| filters.iter().any(|f| matches_filter(r.event(), f))).cloned().collect())
#     }
#     fn read_named(&self, _names: &Names) -> Result<Supporting, Infallible> { Ok(Supporting::default()) }
#     fn count(&self) -> Result<u64, Infallible> { Ok(self.0.lock().unwrap().len() as u64) }
#     fn contains(&self, id: &EventId) -> Result<bool, Infallible> { Ok(self.0.lock().unwrap().contains_key(id)) }
#     fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Infallible> {
#         let mut held = self.0.lock().unwrap();
#         for id in ids { held.remove(id); }
#         Ok(())
#     }
# }
# let keys = Keys::generate();
# let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
#     .custom_created_at(Timestamp::from_secs(1))
#     .finalize(&keys)
#     .unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let store = EventStore::new(MemoryBackend::default());
let filter = Filter::new().kind(Kind::TextNote);

EventCache::persist(&store, vec![record.clone()], BTreeSet::new());

let deadline = Instant::now() + Duration::from_secs(1);
while store.select(&[filter.clone()]).is_empty() && Instant::now() < deadline {
    std::thread::yield_now();
}
assert_eq!(store.select(&[filter]), vec![record]);
```

### Read one complete cache contribution

`EventCache::read` asks for support with the candidates' own coordinates, never their ids: a
candidate's body and relay facts are already in hand from the candidate read itself.

```rust
# use std::collections::{BTreeMap, BTreeSet};
# use std::convert::Infallible;
# use std::sync::{Arc, Mutex};
# use fava_event_model::{Event, EventRecord, Names, Supporting};
# use fava_event_store::{CacheRead, EventCache, EventStore, StoreBackend};
# use nostr::prelude::{EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, Timestamp};
#[derive(Clone)]
struct TrackingBackend {
    record: EventRecord,
    asked_ids: Arc<Mutex<Vec<BTreeSet<EventId>>>>,
}

impl StoreBackend for TrackingBackend {
    type Error = Infallible;

    fn write(&self, _records: &[EventRecord]) -> Result<(), Infallible> { Ok(()) }
    fn read(&self, _filters: &[Filter]) -> Result<Vec<EventRecord>, Infallible> {
        Ok(vec![self.record.clone()])
    }
    fn read_named(&self, names: &Names) -> Result<Supporting, Infallible> {
        self.asked_ids.lock().unwrap().push(names.ids.clone());
        Ok(Supporting::default())
    }
    fn count(&self) -> Result<u64, Infallible> { Ok(1) }
    fn contains(&self, _id: &EventId) -> Result<bool, Infallible> { Ok(true) }
    fn remove(&self, _ids: &BTreeSet<EventId>) -> Result<(), Infallible> { Ok(()) }
}

# let keys = Keys::generate();
# let signed: nostr::prelude::Event = EventBuilder::new(Kind::TextNote, "hello")
#     .custom_created_at(Timestamp::from_secs(1))
#     .finalize(&keys)
#     .unwrap();
# let record = EventRecord::new(Arc::new(Event::from(signed)), Default::default());
let asked_ids = Arc::new(Mutex::new(Vec::new()));
let store = EventStore::new(TrackingBackend { record: record.clone(), asked_ids: asked_ids.clone() });

let read = store.read(&[Filter::new().kind(Kind::TextNote)]);

assert_eq!(read, CacheRead { records: vec![record], support: Supporting::default() });
assert_eq!(asked_ids.lock().unwrap().as_slice(), &[BTreeSet::new()]); // the candidate's own id was never asked for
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
