# fava-events

`fava-events` receives Nostr event records from different sources and reconciles event state. It handles:

- Replaceable/addressable best-version selection.
- Same-ID updates.
- Relay associations and observation times.
- Deletion and expiration.

Callers receive new events and later updates, together with the IDs of replaced or removed events.

## How it works

One `fava-events` worker processes incoming records and scheduled expiry deadlines:

1. Each arrival contributes its event and relay associations directly, without loading the
   stored event or relay history first.
2. For a replaceable/addressable event, it compares the incoming version with the coordinate's
   best-known rank: event ID and `created_at`. Deletion checks request only information about
   the relevant targets, authors and coordinate cutoffs.
3. It submits its replacement, deletion and expiry decisions to the cache, then reports the
   resolved changes through the output callback once the updates are readable.

## Create a fava-events instance

`FavaEvents::new(publications, cache)` installs two dependencies once:

- A `fava_publications::FavaPublications` for querying unfinished publication records.
- An `Arc<dyn fava_event_store::EventCache>` for querying records, obtaining coordinate ranks
  and deletion-target information, and submitting accepted changes.

```rust
# fn example(publications: fava_publications::FavaPublications, cache: std::sync::Arc<dyn fava_event_store::EventCache>) {
let events = fava_events::FavaEvents::new(publications.clone(), cache);
# }
```

`on_change(callback)` installs, once, the `fava_event_model::EventChangeCallback`
(`Arc<dyn Fn(EventChange) + Send + Sync>`) that receives resolved changes. Install it before
feeding events; changes resolved earlier are not replayed.

`FavaEvents` clones share processing, expiry scheduling, cache and callback.

## Submit a record

`accept(record)` queues a `fava_event_model::EventRecord` without waiting for cache work or the
output callback. The record contains the event and relay information; producers complete
any required validation before submitting it.

```rust
use std::collections::BTreeMap;
use std::sync::Arc;
use fava_event_model::EventRecord;
use nostr::prelude::Timestamp;
# fn example(events: &fava_events::FavaEvents, event: fava_event_model::Event, relay: nostr::prelude::RelayUrl) {
events.accept(EventRecord::new(
    Arc::new(event),
    BTreeMap::from([(relay, Some(Timestamp::now()))]),
));
# }
```

In a record's relay map, an absent relay is unknown, `None` marks an intended destination, and
`Some(timestamp)` records when the event was observed on that relay. This time belongs to the
event–relay association; the event's `created_at` remains fixed by its ID.

Submit subsequent arrivals with the same ID, including an unsigned event's later signature.

For replaceable and addressable events, newer `created_at` wins; equal times favor the lower ID.

`event_callback()` returns an `EventRecordCallback` for producers to invoke. It retains the
processing state independently of the `FavaEvents` handle and its publication read dependency.

```rust
# fn example(events: &fava_events::FavaEvents, publications: &fava_publications::FavaPublications) {
let on_record = events.event_callback();
publications.on_event(on_record.clone());
# }
```

## Consume resolved changes

The `on_change` callback receives `EventChange` values:

- `event`: `EventWithRelays { event: Arc<Event>, relays: BTreeSet<RelayUrl> }` for either a
  new event or an update to a known event; absent when the change only replaces or deletes.
- `superseded`: `event` is an older version of its coordinate than the current one.
- `replaces`: IDs of versions `event` supersedes.
- `deletes`: IDs that are deleted (author-checked; a coordinate deletion names the coordinate's
  current version) or expired.

Every field is already resolved: receivers apply IDs and interpret nothing. An arrival that is
already deleted or expired is not emitted as `event`.

`event` carries this arrival's event and relay URLs. Relay observation times remain in the
cache and publication records.

```rust
use std::sync::Arc;
# fn example(events: &fava_events::FavaEvents) {
let on_change: fava_event_model::EventChangeCallback = Arc::new(|change| {
    if let Some(record) = change.event {
        println!("event {}: {} relay URLs", record.event.id, record.relays.len());
    }
    for id in change.replaces {
        println!("replaces: {id}");
    }
    for id in change.deletes {
        println!("deletes: {id}");
    }
});
events.on_change(on_change);
# }
```

Callbacks run on the processing worker; each callback finishes before the next change is
processed. Callback delivery proceeds independently of physical persistence.

## Query events

`query(filters)` queries the installed cache and unfinished publications. All unfinished
publication records participate in event relationships before the requested filters are applied;
a deletion or newer version can affect a result without matching its filter itself.
It combines same-ID records, excludes deleted and expired events, and keeps an older version
when a filter explicitly requests its ID.
Results are ordered by descending `created_at`, then ascending ID, with each filter's limit
applied to the combined records.

`QueryResult { events, replaced, removed }` supplies matching `EventWithRelays` values and the
resolved IDs used for selection.

```rust
# fn example(events: &fava_events::FavaEvents, filters: &[nostr::prelude::Filter]) {
let result = events.query(filters);
for record in result.events {
    println!("event: {}", record.event.id);
}
# }
```

Results reflect information available during that call while queued input continues processing.
Expiration deadlines are registered for the returned records. If the cache contribution cannot
be read, the query still evaluates unfinished publication records.

## Delete and expire events

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target events arrive before or after the deletion request; a target that
arrives after its deletion is not reported at all. A coordinate deletion removes the
coordinate's current version when the deletion is not older than it, and rejects any version at
or before its cutoff that arrives later.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`query`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback.
