# fava-events

`fava-events` receives Nostr event records from different sources and reconciles event state. It handles:

- Replaceable/addressable best-version selection.
- Same-ID updates.
- Relay associations and observation times.
- Deletion and expiration.

Callers receive new events and later updates, together with the IDs of replaced or removed events.

## How it works

`fava-events` processes incoming records and scheduled expiry deadlines:

1. It asks the supplied cache for the information needed to decide replacements or deletions.
2. It determines what the arrival changes and submits its body, relay information and resolved
   updates to the cache.
3. Once those updates are readable, it reports the incoming record and affected IDs through
   the output callback.

Input processing runs on the calling thread; a background thread processes due expirations.
An expiry deadline triggers a removal even without a new arrival. The separately planned input
worker is tracked in [fava-events](../../docs/specs/events.md).

## Create a fava-events instance

`FavaEvents::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>` for querying records, reading event facts and
  submitting accepted changes.
- A `fava_event_model::EventChangeCallback`: an `Arc<dyn Fn(EventChange) + Send + Sync>` invoked
  with resolved changes.

```rust,ignore
let events = fava_events::FavaEvents::new(cache, on_change);
```

`FavaEvents` clones share processing, expiry scheduling, cache and callback. Each `FavaEvents::new`
creates a separate instance.

## Submit a record

`accept(record)` processes a `fava_event_model::EventRecord`, writes its changes to the cache,
then invokes the output callback. The record contains the event body and relay information;
producers complete any required validation before submitting it.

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
Each output record carries that arrival's contribution. The supplied cache combines stored
signatures and relay associations across arrivals.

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

## Query events

`query(filters, additional_query)` queries the cache and calls the supplied function with the
same `&[nostr::Filter]`. That function returns additional matching records as a `Vec<EventRecord>`.
`fava-events` combines the records and event facts into a coherent result: same-ID records merge,
deleted and expired events are excluded, and coordinate replacements respect exact-ID filters.
Results are ordered by descending `created_at`, then ascending ID, with each filter's limit
applied to the combined records.

```rust,ignore
let result = events.query(&filters, &|_| Vec::new());
for record in result.records {
    println!("event: {}", record.id());
}
```

The returned `fava_event_store::CacheRead` contains `records` and their `EventFacts` in `facts`.
It reflects information available during that call. Expiration deadlines are registered for
the returned records.

If a cache fact lookup fails, the query discards that call's entire cache contribution and
still evaluates records returned by `additional_query`. A successful empty fact lookup is a
successful read. Cache diagnostics remain with the supplied cache.

## Delete and expire events

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target bodies arrive before or after the deletion request. A coordinate
deletion applies to matching versions at or before its cutoff.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`query`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback, even when no further events arrive.
