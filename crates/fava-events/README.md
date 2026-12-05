# fava-events

`fava-events` receives Nostr events, each with the relays that accepted or showed it, from
different sources and reconciles event state. It handles:

- Replaceable/addressable best-version selection.
- Same-ID updates.
- Relay unions.
- Deletion and expiration.

Callers receive new events and later updates, together with the IDs of replaced or removed events.

## How it works

One `fava-events` worker processes incoming events and scheduled expiry deadlines:

1. Each arrival contributes its event and relays directly, without loading the stored event or
   relay history first. An arrival that is already deleted or expired is dropped: nothing is
   written and nothing is emitted.
2. For a replaceable/addressable event, it compares the incoming version with the coordinate's
   best-known rank: event ID and `created_at`. Deletion checks request only information about
   the relevant targets, authors and coordinate cutoffs.
3. It builds one resolved `EventChange` and sends it to the cache (`write`) and then to the output
   callback, once the update is readable. The worker supplies the deletion markers and the IDs
   to remove. The cache derives the coordinate pointer from the change.

## Create a fava-events instance

`FavaEvents::new(cache)` installs one dependency once: an
`Arc<dyn fava_event_store::EventCache>` for querying records, obtaining coordinate ranks
and deletion-target information, and submitting accepted changes. Unfinished publications are
ordinary arrivals: the publisher submits each record, so they reach the cache and queries like
any other event.

```rust
# fn example(cache: std::sync::Arc<dyn fava_event_store::EventCache>) {
let events = fava_events::FavaEvents::new(cache);
# }
```

`on_change(callback)` installs, once, the `fava_event_model::EventChangeCallback`
(`Arc<dyn Fn(EventChange) + Send + Sync>`) that receives resolved changes. Install it before
feeding events; changes resolved earlier are not replayed.

`stop_callback()` returns the `fava_event_model::EventStopCallback` the publisher calls with the ID
of a stopped publication's event. It runs on the same worker as the arrivals. An event no relay
has accepted or shown leaves the cache (`stop`) and observers get `deletes: [id]`; a stopped
deletion's markers go with it; a stopped current version restores any confirmed version it
displaced during this session (if unexpired and undeleted). An event any relay has accepted or
shown stays.

`FavaEvents` clones share processing, expiry scheduling, cache and callback.

## Submit an event

`accept(record)` queues an untrusted `fava_event_model::EventWithRelays` without waiting for cache
work or the output callback. The relays are those that accepted the event (`OK` true) or returned it
on a REQ; a relay it is merely intended for is not included.

Every arrival submitted via `accept`, `event_callback`, or `input` is verified (`VerifyTrust::Untrusted`),
even when `record.relays` is empty: the worker reuses the signed copy of that id it already holds
(in memory, else in the cache) with the relay added when the arrival's signature equals the held
one; the relay's body plays no part. An arrival with a different or no signature is skipped: no
relay is credited and nothing is delivered. With no signed copy held, it verifies the id and
signature via `fava_event_model::rules::verify_event`. A failing event is dropped.

`accept_local(record)` and `local_event_callback()` opt into `VerifyTrust::TrustedLocal` for local
publication drafts that may not be signed yet.

```rust
use std::sync::Arc;
use fava_event_model::EventWithRelays;
# fn example(events: &fava_events::FavaEvents, event: fava_primitives::Event, relay: fava_primitives::RelayUrl) {
events.accept(EventWithRelays {
    event: Arc::new(event),
    relays: [relay].into(),
});
# }
```

Submit subsequent arrivals with the same ID, including an unsigned event's later signature.

For replaceable and addressable events, newer `created_at` wins; equal times favor the lower ID.

`event_callback()` returns an `EventCallback` for producers to invoke. It retains the
processing state independently of the `FavaEvents` handle.

```rust
# fn example(events: &fava_events::FavaEvents, record: fava_event_model::EventWithRelays) {
let on_record = events.event_callback();
on_record(record);
# }
```

`input()` returns an `EventInput` (`record` plus `settled`) for producers whose own facts must
follow their events. `record` takes an arrival and an optional continuation: the worker calls it
after handling the arrival, and after `on_change`, with `Some(Arc<Event>)` when the event is valid
and kept or already held (a repeat gets the held copy; superseded and ephemeral events count) and
`None` when it was rejected, deleted or expired. `settled` runs its task on the worker after every
arrival queued before it has been delivered or rejected. `fava-relay` hears an event's
`on_event_seen` through the continuation and applies a relay's `EOSE` through `settled`.
`fava-events` knows nothing about requests.

## Consume resolved changes

The `on_change` callback receives `EventChange` values:

- `event`: `EventWithRelays { event: Arc<Event>, relays: BTreeSet<RelayUrl> }` for either a
  new event or an update to a known event; absent when the change only replaces or deletes.
- `superseded`: `event` is an older version of its coordinate than the current one.
- `replaces`: IDs of versions `event` supersedes.
- `deletes`: IDs that are deleted (author-checked; a coordinate deletion names the coordinate's
  current version) or expired.
- `mark_deleted`: author-qualified ID markers and coordinate cutoffs for future arrivals.

Every field is already resolved. An arrival that is already deleted or expired is not emitted
as `event`.

`event` carries this arrival's event and the relays that accepted or showed it.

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

`query(filters, admitted_relays)` is the cache's query and returns `Result<Vec<EventWithRelays>, CacheError>`.
The cache owns the result: it never returns a deleted or expired event, and replacements are
hard-deleted while superseded late arrivals are never written to storage.
Results are ordered by descending `created_at`, then ascending ID. The cache applies each
filter's limit (500 when a filter has none; an explicit limit wins, even when larger) and
`admitted_relays` (`Some` returns only events seen on one of those relays), so the answer can
hold fewer events than a limit while more match. `fava-events` filters nothing itself.

Callback delivery, queries and `event(id)` share live `Arc<Event>` values by ID. A signed arrival
upgrades an unsigned event. `event(id)` returns `Option<Arc<Event>>` through a weak lookup:
the cache or a consumer must retain the event for a later lookup to find it.

```rust
# fn example(events: &fava_events::FavaEvents, filters: &[fava_primitives::FilterSnapshot]) -> Result<(), fava_events::CacheError> {
for record in events.query(filters, None)? {
    println!("{}: {}", record.event.id, record.event.content);
}
# Ok(())
# }
```

Results reflect information available during that call while queued input continues processing.
Expiration deadlines are registered for the returned records.

## Delete and expire events

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target events arrive before or after the deletion request; a target that
arrives after its deletion is not reported at all. A coordinate deletion removes the
coordinate's current version when the deletion is not older than it, and rejects any version at
or before its cutoff that arrives later.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`query`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback. An event that expired while nothing was running is dropped by the cache when a
query finds it, and the cache deletes it; no deadline is scheduled for it.
