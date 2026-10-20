# fava-events

`fava-events` receives Nostr event records from different sources and reconciles event state. It handles:

- Replaceable/addressable best-version selection.
- Same-ID updates.
- Relay associations and observation times.
- Deletion and expiration.

Callers receive new events and later updates, together with the IDs of replaced or removed events.

## How it works

`fava-events` keeps a queue of incoming records and scheduled expiry deadlines. Its background
worker processes both:

1. It asks the supplied cache for the information needed to decide replacements or deletions.
2. It determines what the arrival changes and submits its body, relay information and resolved
   updates to the cache.
3. Once those updates are readable, it reports the incoming record and affected IDs through
   the output callback.

An expiry deadline triggers a removal through the same processing path, even without a new
arrival.

## Create a fava-events instance

`Events::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>` for reading candidates, coordinate ranks and
  deletion targets, and submitting accepted changes.
- A `fava_event_model::EventChangeCallback`: an `Arc<dyn Fn(EventChange) + Send + Sync>` invoked
  with resolved changes.

```rust,ignore
let events = fava_events::Events::new(cache, on_change);
```

`Events` clones share processing, expiry scheduling, cache and callback. Each `Events::new`
creates a separate instance.

## Submit a record

`accept(record)` queues a `fava_event_model::EventRecord` for background processing without
waiting for cache work or the output callback. The record contains the event body and relay
information; producers complete any required validation before submitting it.

```rust,ignore
events.accept(EventRecord::new(
    Arc::new(event),
    BTreeMap::from([(relay, Some(Timestamp::now()))]),
));
```

In a record's relay map, an absent relay is unknown, `None` marks an intended destination, and
`Some(timestamp)` records when the event was observed on that relay. This time belongs to the
event–relay association; the event's `created_at` remains fixed by its ID.

Submit subsequent arrivals with the same ID, including an unsigned event's later signature.

For replaceable and addressable events, newer `created_at` wins; equal times favor the lower ID.

## Consume resolved changes

`on_change` receives `EventChange` values:

- `record`: the incoming record, for either a new event or an update to a known event; absent
  for expiry-only changes.
- `replaced`: IDs replaced at the same coordinate.
- `removed`: deleted or expired IDs.

`record` carries this arrival's contributions, to combine with earlier updates for that ID.
Deletion reports retain targets qualified by the deleting author and coordinate time cutoffs,
including targets whose bodies have not arrived.

```rust,ignore
let on_change: fava_event_model::EventChangeCallback = Arc::new(|change| {
    if let Some(record) = change.record {
        println!("record {}: {} relay updates", record.id(), record.relays().len());
    }
    for id in change.replaced {
        println!("replaced: {id}");
    }
    for id in change.removed {
        println!("removed: {id}");
    }
});
```

Before invoking the callback, `fava-events` makes its accepted updates readable through the
supplied `EventCache`. Callback delivery proceeds independently of physical persistence.

## Seed a read

`seed(filters, pending)` reads cache candidates and calls `pending` with the requested
`&[nostr::Filter]`. This caller-supplied function returns a `Vec<EventRecord>` of additional
matches, which may include unsigned events.

```rust,ignore
// `pending_record` already matches `filters`.
let candidates = events.seed(&filters, &|_| vec![pending_record.clone()]);
for record in candidates.records {
    println!("candidate: {}", record.id());
}
```

`fava-events` returns candidates with replacement/deletion decisions and schedules their expiry.
The result reflects records available during that call while input processing continues.

## Delete and expire events

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target bodies arrive before or after the deletion request. A coordinate
deletion applies to matching versions at or before its cutoff.

When a deletion check needs more information, `fava-events` may report a record before the check
completes and later report its removal if it is deleted.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`seed`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback, even when no further events arrive.
