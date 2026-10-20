# fava-events

`fava-events` receives Nostr event records from different sources and reconciles event state. It handles:

- Best-version selection for replaceable and addressable events.
- Same-ID event updates: repeated IDs refer to the same event.
- Relay associations and observation times supplied with each arrival.
- Deletion and expiration, reporting the resulting changes through the supplied callback.

Producers supply records that have passed any required validation and continue while
`fava-events` processes them in the background.

## Create a fava-events owner

`Events::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>` for obtaining matching records, coordinate ranks
  and deletion-target information, and submitting the updates `fava-events` decides.
- A `fava_event_model::EventChangeCallback`: an `Arc<dyn Fn(EventChange) + Send + Sync>` invoked
  with resolved changes. The caller supplies its behavior.

```rust,ignore
// Both arguments are supplied by the caller.
let events = fava_events::Events::new(cache, on_change);
```

`fava-events` owns its processing worker and expiry scheduling. Each `Events::new` creates an
independent owner; cloning an `Events` handle shares that owner, its cache and callback.

## Submit a record

`accept(record)` hands one `fava_event_model::EventRecord` to the processing worker and returns.
The record carries the event body and relay information contributed by this arrival. Returning
marks the handoff; the output callback runs separately as processing resolves changes.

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

Submit the body and associations from each arrival, including repeated copies. `fava-events`
treats repeated IDs as updates to one event and passes on the signature and relay information
contributed by each arrival. An unsigned event can later be supplied with its signature under
the same ID.

For replaceable and addressable events, `fava-events` compares the incoming event with the
best-known coordinate rank: event ID and `created_at`. Newer `created_at` wins; equal times favor
the lower ID. It submits the chosen winner through `EventCache`.

## Consume resolved changes

The callback supplied to `Events::new` receives `EventChange` values from `fava-events` processing,
off the submitting producer's call stack. A change identifies:

- The incoming record update for input processing; expiry-only changes carry removals.
- Superseded IDs: older versions replaced at the same coordinate, distinct from deletion.
- Removed IDs: events deleted or expired.

Deletion reports identify the author and targets, with a time cutoff for coordinate deletions.
They include deletion requests whose target bodies are absent from the supplied cache.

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

Before invoking the callback, `fava-events` makes its accepted updates readable through the
supplied `EventCache`. Callback delivery proceeds independently of physical persistence.

## Seed a read

`seed(filters, pending)` obtains initial candidates from the cache and the caller-supplied
`pending` function. For that call, the function receives the requested `&[nostr::Filter]` and
returns additional matching records as a `Vec<EventRecord>`, which may include unsigned events.
The caller supplies this additional state.

```rust,ignore
// This read has no additional pending records.
let candidates = events.seed(&filters, &|_| Vec::new());
```

`fava-events` combines these records with the matching cache records, determines which candidates
are superseded or deleted, and schedules their expiry. The result contains candidates and the
replacement/deletion decisions needed to interpret them. It reflects records available during
that call; processing of handed-over records proceeds independently.

## Delete and expire events

For a deletion, `fava-events` retrieves the named targets or affected coordinate versions and checks
authorship and any coordinate time cutoff. It tells the cache which events are deleted and
submits deletion targets qualified by the deleting author, including targets that have not
arrived yet.

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target bodies arrive before or after the deletion request. A coordinate
deletion applies to matching versions at or before its cutoff.

When a deletion check needs more information, `fava-events` may report a record before the check
completes and later report its removal if it is deleted. This favors a fast ordinary arrival path.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`seed`. When a deadline becomes due, `fava-events` removes the record and reports its ID through
the callback, even when no further events arrive.

## Receive ephemeral events

Ephemeral events use the same `accept`, interpretation and callback paths as other kinds,
including same-ID signing updates, deletion and expiry. `fava-events` reports their changes as
ordinary `EventChange` values.
