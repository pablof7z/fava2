# fava-events

Interprets incoming Nostr events and reports what they change: which version replaces another,
which events a deletion removes, and when events expire. All producers use the same input.
Submitting a record returns without waiting for cache lookups, persistence or output callbacks.

`fava-events` owns these event decisions. The supplied cache stores bodies, event–relay
associations and resolved metadata. The supplied output callback receives the resolved changes.
`fava-events` owns no observation registrations, filter limits, relay requests or network connections.
Input producers perform any required validation before submitting a record.

## Create a fava-events owner

`Events::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>`. It supplies matching records and targeted metadata
  and accepts resolved updates. The contract makes accepted updates readable independently of
  physical persistence. `fava-events` does not choose or inspect the cache implementation.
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
use std::collections::BTreeMap;
use std::sync::Arc;
use fava_event_model::EventRecord;
use nostr::prelude::Timestamp;

// `event` is an already-admitted fava_event_model::Event.
events.accept(EventRecord::new(
    Arc::new(event),
    BTreeMap::from([(relay, Some(Timestamp::now()))]),
));
```

In a record's relay map, an absent relay is unknown, `None` marks an intended destination, and
`Some(timestamp)` records when the event was observed on that relay. This time belongs to the
event–relay association. It does not change the event's `created_at`, which is fixed by its ID.

Submit the body and the associations you have. There is no need to ask whether the cache already
contains the event or to retrieve its previous relay set. The cache adds associations idempotently,
keeps observed times over intentions, and preserves an existing signature when an unsigned copy
arrives. An unsigned event can gain its signature later under the same ID. Repeated arrivals do
not become separate events.

For replaceable and addressable events, `fava-events` obtains the best-known rank for that coordinate
and compares it with the incoming event. Newer `created_at` wins; equal times favor the lower
event ID. The cache stores the winner `fava-events` chooses. Its pending updates are already visible
to subsequent decisions, independently of physical writes. `fava-events` requests the metadata
needed for the decision rather than loading an unrelated body or relay history.

Returning from `accept` means the record has been handed over. It does not mean the output
callback has run.

## Consume resolved changes

The callback supplied to `Events::new` receives `EventChange` values from `fava-events` processing,
off the submitting producer's call stack. A change identifies:

- The incoming record update, when present. An expiry-only change has no incoming record.
- Superseded IDs: older versions replaced at the same coordinate, distinct from deletion.
- Removed IDs: events deleted or expired.

Resolved deletion effects retain author, target and coordinate cutoff information. Their scope
does not depend on whether the supplied cache still holds every affected body.

For example, after Alice's profile v1, receiving v3 reports v3 and that v1 is superseded. A later
v2 does not make v3 cease to be current. Another relay reporting v3 adds that relay's information
to the same event. A record update contributes the information from that arrival; it is not a
replacement for all previously known relay information. `fava-events` does not reload the
complete relay history first.

`fava-events` makes resolved cache updates logically visible before reporting them. The callback does
not certify a physical disk write. Cache failures remain cache diagnostics.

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
for those candidates, and schedules their expiry. The result supplies candidates and resolved
metadata, not a retained observation or a final limited result set. `seed` neither registers an
observer nor starts relay work. It does not wait for the processing worker to consume all
previously submitted records.

## Delete and expire events

For a deletion, `fava-events` retrieves the named targets or affected coordinate versions and checks
authorship and any coordinate time cutoff. It tells the cache which events are deleted and
records author-scoped target metadata for targets that have not arrived yet. The cache stores
these decisions instead of interpreting the deletion event again.

If Alice requests deletion of Alice's event and Bob's event, only Alice's event is removed.
This holds whether the target bodies arrive before or after the deletion request. A coordinate
deletion does not remove a version newer than its cutoff.

Deletion checks favor a fast ordinary arrival path. When relevant metadata is cold, an event may
appear briefly while a targeted check completes, then be retracted if it is deleted. Evicting
an acceleration entry does not erase deletion knowledge retained by the supplied cache. The cache
contract and its retention determine which historical metadata remains available.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`seed`. A deadline removes the record and reports that removal without requiring another incoming
event. Callers do not drive an expiry sweep, and expiry is not a change to `created_at`.

## Receive ephemeral events

Ephemeral events use the same `accept` and resolved-change paths as other kinds,
including same-ID signing updates, deletion and expiry. The logical cache skips their bodies and
event–relay associations before enqueueing physical writes; no adapter retains or returns them.
`fava-events` still reports their resolved changes through the ordinary callback. There is no
separate occurrence API or cache-backed ephemeral history.
