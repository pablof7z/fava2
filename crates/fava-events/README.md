# fava-events

Interprets incoming Nostr events and reports what they change: which version replaces another,
which events a deletion removes, and when events expire. Relay receivers and local publishers
use the same input. Submitting a record returns without waiting for cache lookups, persistence
or live-view updates.

`fava-events` owns these event decisions. The supplied cache stores bodies, event–relay associations
and resolved metadata. `fava-observations` uses its changes to maintain filtered views; `fava-events`
does not own observation registrations, filter limits, relay requests or network connections.
Input producers perform any required validation before submitting a record.

## Create a fava-events owner

`Events::new(cache, on_change)` takes two dependencies:

- An `Arc<dyn fava_event_store::EventCache>`. It supplies matching records and targeted metadata
  and accepts resolved updates. A cache is required; use the memory adapter when persistence is
  unnecessary, or an adapter such as SQLite for storage across runs.
- A `fava_event_model::EventChangeCallback` for consumers of resolved changes. Connect it to
  `fava-observations` to drive live views, or supply another callback when composing `fava-events` directly.

```rust,ignore
// `cache` is supplied by the app; `views` is its fava-observations owner.
let events = fava_events::Events::new(cache, views.change_callback());
```

`fava-events` owns its processing worker and expiry scheduling. Each `Events::new` creates an independent
owner; cloning an `Events` handle shares that owner, its cache and callback. `fava` supplies the
connections between these owners when using the assembled library.

## Submit a record

`accept(record)` hands over one complete `fava_event_model::EventRecord`: an event body plus the
relay information contributed by this arrival. `fava-events` processes records on its own worker,
so `fava-relay` can keep reading frames and `fava-publications` can continue its delivery work.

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
to subsequent decisions, independently of physical writes. Adapter-local indexes and caches make
these targeted checks fast without moving Nostr interpretation into storage.

Returning from `accept` means the record has been handed over. It does not mean a live view has
consumed the change. Use the view's normal snapshot-and-wake interface to observe its results.

## Consume resolved changes

The callback supplied to `Events::new` receives `EventChange` values as `fava-events` processes input
and expirations. A change identifies the incoming record update when present, superseded IDs,
and deleted or expired IDs. Deletion effects retain the author and target information needed to
affect bodies that a view still holds after cache eviction.

For example, after Alice's profile v1, receiving v3 reports v3 and that v1 is superseded. A later
v2 does not make v3 cease to be current. Another relay reporting v3 adds that relay's information
to the same event. Consumers merge that information into what they already hold; an arrival does
not require `fava-events` to reload the complete relay history first.

Supersession differs from removal. An observation following current profiles drops v1, while a
view explicitly requesting v1's ID can retain it. Deletion and expiry remove a matching body even
from an exact-ID view. `fava-observations` owns those memberships, matching, relay admission, ordering
and limits. It applies effects resolved by `fava-events` directly to held records and owns any coalescing
of work for the same view.

`fava-events` makes resolved cache updates logically visible before reporting them. The callback does
not certify a physical disk write. Cache failures remain cache diagnostics rather than query or
observer errors.

## Seed a read

`seed(filters, pending)` obtains initial candidates from the cache and the caller-supplied
`pending` function. `fava` supplies `Publications::pending`, which returns matching unfinished
publication records, including records still waiting for a signature or relay delivery. `fava-events`
does not own that publication state or the function's lifetime.

```rust,ignore
let candidates = events.seed(&filters, &|filters| publications.pending(filters));
```

`fava-events` resolves the relationship metadata needed for those candidates and schedules their expiry.
`fava-observations` performs final matching, relay admission, ordering and per-filter limits after
combining the sources. Its count path ignores those limits. Unfinished publications remain
available to this read path while submitted records are being processed.

Seeding is for initial views, one-shot reads and changed filters. Incoming changes update held
views directly. Reading a cached match does not suppress relay work requested by the caller;
`fava-subscriptions` owns that work separately.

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
an acceleration entry does not erase retained deletion knowledge in a backing store; the bounded
memory adapter remains subject to its own retention policy.

Views also apply resolved deletions to their held bodies after cache eviction. Deleting one of
20 held results leaves 19: deletion does not fetch another event merely to fill the limit.
Future matching arrivals still update the view normally.

NIP-40 expiration is scheduled by `fava-events` for records received through `accept` or returned by
`seed`. A deadline removes the record and reports that removal without requiring another incoming
event. Callers do not drive an expiry sweep, and expiry is not a change to `created_at`.

## Receive ephemeral events

Ephemeral events use the same `accept`, resolved-change and live-view paths as other kinds,
including same-ID signing updates, deletion and expiry. The logical cache skips their bodies and
event–relay associations before enqueueing physical writes; no adapter retains or returns them.
A live view can keep an ephemeral body it already received. There is no separate occurrence API
or cache-backed ephemeral history.
