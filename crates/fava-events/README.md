# fava-events

Shared event facts and synchronous producer input. Relay and Publications use injected
`fava_event_model::RecordSink` callbacks; Fava only assembles the owners.

`Events::new(cache, output)` takes a required `Arc<dyn EventCache>` and a shared
`ChangeSink`. `update(record)` reads named cache facts, merges signature and relay
information, identifies supersession/deletion, makes the cache input readable, and emits one
`EventChange`. The callback runs after the Events mutation lock is released.

Supersession is distinct from deletion and expiry: latest-version views drop the prior version,
while an explicit-ID view can retain its named body. Events sends supplied coordinate winners to
storage, so writing an older body never promotes it to current. Physical retention belongs to
the backend; this is not an archive guarantee.

`seed(filters, pending)` delegates candidate matching to the cache and a borrowed
unfinished-publication reader. It returns `CacheRead` for Observations' final selection.
Events holds no second filter matcher, body-query store or view registration.

Events schedules ingested and seeded expiry IDs using one worker and ID/deadline metadata.
Expiry sends hard removals to the cache and Observations without waiting for new input.
It performs no signature/id validation; the receiving input edge owns that.

`fava-observations` owns views, final matching, admission, ordering, limits and delivery.
`fava-subscriptions` uses routing and manages per-relay demand.

```rust
use std::sync::{Arc, mpsc};
use fava_event_model::EventRecord;
use fava_event_store::{EventStore, StoreBackend};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_events::Events;
use nostr::prelude::{EventBuilder, Filter, FinalizeEvent, Keys, Kind, Timestamp};

let keys = Keys::generate();
let profile = |at: u64| {
    let event = EventBuilder::new(Kind::Metadata, at.to_string())
        .custom_created_at(Timestamp::from_secs(at))
        .finalize(&keys).unwrap();
    EventRecord::new(Arc::new(event.into()), Default::default())
};
let first = profile(1);
let second = profile(2);
let backend = SqliteStoreBackend::open(":memory:").unwrap();
let mut facts = fava_event_model::Supporting::default();
facts.newest.insert(first.event().coordinate().unwrap(), first.event().clone());
backend.write(std::slice::from_ref(&first), &facts).unwrap();
let (sent, changes) = mpsc::channel();
let events = Events::new(
    Arc::new(EventStore::new(backend)),
    Arc::new(move |change| { sent.send(change).unwrap(); }),
);
let seeds = events.seed(&[Filter::new().kind(Kind::Metadata)], &|_| vec![]);
assert_eq!(seeds.records, vec![first.clone()]);
events.update(second.clone());
let change = changes.recv().unwrap();
assert_eq!(change.record, Some(second));
assert!(change.superseded.contains(&first.id()));
```

