# fava-events

`fava-events` receives event records from different sources and reconciles event state. It handles:

- Best-version selection for replaceable and addressable events.
- Same-ID event updates: repeated IDs refer to the same event.
- Relay associations and observation times supplied with each arrival.
- Deletion and expiration, reporting the resulting changes through the supplied callback.

The supplied cache performs additive body, signature and relay-association merging. Producers
supply records that have passed any required validation; handing them over lets the producer
continue while `fava-events` processes them in the background.

## Create a fava-events owner

`Events::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>`. It supplies matching records and targeted metadata
  and accepts resolved updates. The contract makes accepted updates readable independently of
  physical persistence.
- A `fava_event_model::EventChangeCallback`: an `Arc<dyn Fn(EventChange) + Send + Sync>` invoked
  with resolved changes. The caller supplies its behavior.

```rust,ignore
// Both arguments are supplied by the caller.
let events = fava_events::Events::new(cache, on_change);
```

`fava-events` owns its processing worker and expiry scheduling. Each `Events::new` creates an
independent owner; cloning an `Events` handle shares that owner, its cache and callback.

## Submit a record

`accept(record)` hands over one complete `fava_event_model::EventRecord`: an event body plus the
relay information contributed by this arrival. `fava-events` processes records on its own worker,
allowing the producer to continue independently.

```rust,ignore
// `event` is an already-admitted fava_event_model::Event.
events.accept(EventRecord::new(
    Arc::new(event),
    BTreeMap::from([(relay, Some(Timestamp::now()))]),
));
```

In a record's relay map, an absent relay is unknown, `None` marks an intended destination, and
`Some(timestamp)` records when the event was observed on that relay. This time belongs to the
event–relay association; the event's `created_at` remains fixed by its ID.

Submit the body and the associations from this arrival directly, including repeated copies.
The cache merges these updates idempotently: associations accumulate, observed times take
precedence over intentions, and a known signature is preserved. An unsigned event can gain its
signature later under the same ID.

For replaceable and addressable events, `fava-events` obtains the best-known rank for that coordinate
and compares it with the incoming event. Newer `created_at` wins; equal times favor the lower
event ID. The cache stores the winner `fava-events` chooses. Its pending updates are already visible
to subsequent decisions, independently of physical writes.

Returning from `accept` marks the handoff. The output callback runs separately as processing
resolves changes.

## Consume resolved changes

The callback supplied to `Events::new` receives `EventChange` values from `fava-events` processing,
off the submitting producer's call stack. A change identifies:

- The incoming record update, when present. An expiry-only change has no incoming record.
- Superseded IDs: older versions replaced at the same coordinate, distinct from deletion.
- Removed IDs: events deleted or expired.

Resolved deletion effects retain author, target and coordinate cutoff information, including
targets whose bodies are absent from the supplied cache.

```rust,ignore
let on_change: fava_event_model::EventChangeCallback = Arc::new(|change| {
    if let Some(record) = change.record {
        println!("record {}: {} relay updates", record.id(), record.relays().len());
    }
    for id in change.superseded {
        println!("superseded: {id}");
    }
    for id in change.removed {
        println!("removed: {id}");
    }
});
```

For example, after Alice's profile v1, receiving v3 reports v3 and that v1 is superseded. A later
v2 leaves v3 current. Another relay reporting v3 adds that relay's information to the same event.
Each record update contributes the information from that arrival, to be combined with previously
received information.

`fava-events` makes resolved cache updates logically visible before reporting them. Physical
persistence proceeds independently of callback delivery.

## Seed a read

`seed(filters, pending)` obtains initial candidates from the cache and the caller-supplied
`pending` function. This function receives the requested `&[nostr::Filter]` and returns additional
matching records as a `Vec<EventRecord>`. It is called for that seed operation; its records can
include unsigned events. The caller owns this additional state and decides how to obtain it.

```rust,ignore
// This read has no additional pending records.
let candidates = events.seed(&filters, &|_| Vec::new());
```

`fava-events` combines the cache and supplied records, resolves the relationship metadata needed
for those candidates, and schedules their expiry. The result contains candidates and resolved
metadata. A seed reflects the cache data and supplied records available during that call;
processing of handed-over records proceeds independently.

## Delete and expire events

For a deletion, `fava-events` retrieves the named targets or affected coordinate versions and checks
authorship and any coordinate time cutoff. It tells the cache which events are deleted and
records author-scoped target metadata for targets that have not arrived yet. The cache stores
the resolved decisions.

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target bodies arrive before or after the deletion request. A coordinate
deletion applies to matching versions at or before its cutoff.

Deletion checks favor a fast ordinary arrival path. When relevant metadata needs loading,
`fava-events` may report a record before the check completes and later report its removal if it
is deleted. The supplied cache's contract and retention determine which historical metadata is
available for these checks.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`seed`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback, even when no further events arrive.

## Receive ephemeral events

Ephemeral events use the same `accept`, interpretation and callback paths as other kinds,
including same-ID signing updates, deletion and expiry. `fava-events` reports their resolved
changes as ordinary `EventChange` values. Their cache eligibility is governed by the supplied
`EventCache` contract.
