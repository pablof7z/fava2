# fava-observations

Owns event reads: filters, final selection, limits, live results and the records each observation
holds. Seeds come from the assembly-provided Events query; changes arrive from Events. This crate
does not route requests or retain relay REQs.

`Request` accepts fixed filters or a `Live<Vec<Filter>>`. An observation exposes its applied filters
and records as live values. Subscriptions uses the filters to maintain relay demand. Query and
count use the same selection rules; count ignores filter limits.

Replacement removes an old version from ordinary filters but preserves it through an explicit-id
filter. Deletion and expiry remove it from either. An incoming change refreshes only observations
holding an affected id or matching its record. Opening reads a best-effort seed, without an atomic
handoff between seed and live changes.

```rust
use std::sync::Arc;
use fava_event_model::{EventChange, EventRecord};
use fava_event_store::CacheRead;
use fava_observations::{Observations, Seed};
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
let views = Observations::new();
// This host has no stored seeds; incoming changes still update its live views.
let seed: Seed = Arc::new(|_| CacheRead::default());
let latest = views.observe(Filter::new().kind(Kind::Metadata), seed.clone(), None);
let exact = views.observe(Filter::new().id(first.id()), seed, None);
let receive = views.receiver();
receive(EventChange { record: Some(first.clone()), ..Default::default() });
receive(EventChange {
    record: Some(second.clone()),
    superseded: [first.id()].into(),
    ..Default::default()
});
assert_eq!(latest.records().snapshot()[0].id(), second.id());
assert_eq!(exact.records().snapshot()[0].id(), first.id());
```

The host supplies `Seed` from Events and forwards its `EventChange`s through `receiver()`;
the empty seed above makes this example independent of a storage implementation.
