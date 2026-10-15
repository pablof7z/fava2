# fava-events

`fava-events` is the one place that decides, for every incoming Nostr event, whether it is worth
keeping and who should see it. It does not talk to relays, does not know about storage formats, and
does not check signatures — those are other crates' jobs. For each event it decides one of: this is
new, this is a better version of something already held, this is a deletion, or this is a throwaway
(ephemeral) event shown once and never kept — then applies that decision to its own records and lets
every open observation recompute its result accordingly.

## What it owns

`Events` holds:

- **Direct records.** A map of event id to `EventRecord` (an event body plus the relays it has been
  seen on or is intended for), built entirely from what callers hand it through `update`. Alongside
  the records, it keeps the *support facts* that let it judge future input without re-deriving them:
  which deletions it has seen, and, per replaceable/addressable coordinate (e.g. "alice's profile"),
  the newest version known so far. Keeping these facts separately from the bodies means a deletion or
  a newer version is never forgotten even after the body it applies to has expired and been dropped.
- **Attached sources.** A plain list of read-only lookups (`Arc<dyn Source>`) added with
  `add_source`. Each one can be asked "what matches this filter" and "what do you know about these
  specific ids/coordinates", the same two questions `Events` asks itself. They are folded into every
  selection unconditionally, not behind any flag.
- **An optional cache handle.** At most one `Arc<dyn EventCache>`, given once at construction. Unlike
  the sources list, this one is gated per call by a `cache: bool` the caller passes in — but only for
  reads: `update` always persists an admitted, useful record to a configured cache regardless of that
  flag.
- **The set of live observations.** Every currently open `Observation`, held weakly so a dropped
  `Observation` disappears from this list on its own, with no explicit unregistration step needed.
  Each observation also keeps its own cache snapshot, taken once when it opens or refilters; after
  that it is never reread from the cache — later updates and expiry only shrink it (records it held
  get deleted, replaced or expired out of it), they never add to it or requery the cache.
- **The expiry worker and its one next deadline.** A single background thread sleeps until the
  earliest expiration time found across every open observation's current records, then wakes once to
  remove whatever has expired and refresh observations. There is one shared deadline rather than a
  timer per record, so expiry is one scheduled wakeup regardless of how many records are retained,
  rather than one wakeup per record.

Two more fields are plumbing rather than part of the crate's job: a mutation lock that serializes
updates, registrations and refreshes against each other, and a closed flag set by `shutdown`. `Events`
itself is a cheap `Clone` — a handle onto one shared `Arc`-backed owner; `fava` and `fava-subscriptions`
each hold their own clone of the same owner rather than passing references around.

## What changing state it exposes, and how crates react

`Events::observe(filters, cache, admitted_relays)` opens an `Observation`. `admitted_relays` controls
which records are visible by relay: `None` admits every record, `Some(set)` admits a record only if
one of the relays it is known on — intended or already observed — is in that set. `Observation`'s
`records()` method returns a `Live<Arc<[EventRecord]>>` — a continuously updated view (the primitive
comes from the shared `fava-live` crate) of the combined, deduplicated, newest-version-only set of
records that currently match the observation's filters, pulled together from direct records, every
attached source, and the observation's own cache snapshot (when cache is enabled). A new `update`, a
new `add_source`, or a record expiring makes every open observation recompute this view from direct
records, attached sources, and its already-taken cache snapshot; the cache itself is not re-read on
these refreshes, only Events' own held state is.

Separately, `occurrences()` returns an `Occurrences` handle onto a drained queue of transient matches
— events of an ephemeral kind, which are shown once and never retained. `Occurrences::next()` pops the
oldest one; `changes()` gives a wakeup signal for when the queue has something new.

`fava-subscriptions` is the one crate that calls `Events::observe`. `Subscriptions::subscribe` opens
one observation per app-level subscription, passing the app's resolved filters, cache choice and
relay admission. It hands the observation's `records()` and `occurrences()` straight through as the
`Subscription`'s own `records()`/`occurrences()`, so the app reads `fava-events`' live view without
any translation in between. When the app's request or routing changes, `fava-subscriptions` calls
`observation.refilter(...)` to swap the filters (and cache/admission) in place rather than opening a
new observation.

No other crate reads `Events::observe` or touches an `Observation` directly — routers and other
callers only ever reach this through `fava.subscribe`, which is backed by `fava-subscriptions`.

`Events::query` and `Events::count` are the non-live counterpart: a one-shot snapshot of the same
combined selection, for callers that want a single answer rather than a standing view. `fava`'s
`Scoped::query`/`Scoped::count` are the production callers, passing the same scope-derived
`cache`/`admitted_relays` values that `observe` takes.

## What external state it observes from other crates

The only external state `fava-events` reads is the optional cache, through the `Source`/`EventCache`
traits. Today that cache is `fava_event_store::EventStore<B>`. A cache read is only performed when the
calling scope has its cache flag on; it contributes candidate record bodies (with their relay facts)
that match the filter, plus that backend's deletion and newest-coordinate facts for those same
candidates' coordinates — deletions come back unfiltered rather than scoped to any particular id or
coordinate. If the physical read fails, `fava-events` sees nothing: a failed cache read just produces
an empty contribution for that one call, not an error. (The failure itself is counted by the cache's
own `EventStoreStatus`, which `fava-events` neither reads nor exposes.)

Beyond the cache, `add_source` is a general extension point: anything implementing `Source` can be
added so its records and support facts are folded into every selection. Today it is exercised only by
`fava-events`' own unit tests — every call to `add_source` in this crate lives inside its
`#[cfg(test)]` module; no production crate adds itself as a source yet.

This is distinct from how `fava-relay` and `fava-publications` actually reach `fava-events` today:
both push full `EventRecord`s into `Events::update` through one shared callback (`RecordSink`), handed
to each `Relay` and to `Publications::open_with_delivery` by `fava`'s assembly code. That is a push
relationship, not a pull — `fava-events` does not read either crate's state as a `Source`; it is only
given records as they arrive. A publication can push the same event through this path twice: once
unsigned (`Event.sig: None`) when it is first queued, and again once it is signed. `fava-events`
merges the two by event id — a later body with a signature replaces an earlier one without it — so
the signed body is what every observation ends up holding once it arrives.

`fava-events` does not depend on and does not know about `fava-scope`, `fava-relay`,
`fava-publications`, or `fava-subscriptions`. It takes plain `bool` and `Option<BTreeSet<RelayUrl>>`
values for cache and relay admission — callers resolve those from whatever scope or policy they use;
`fava-events` has no notion of a "scope".

## Public API

```rust
# use std::sync::Arc;
# use fava_event_model::{Event, EventRecord};
# use fava_events::Events;
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind};
# let keys = Keys::generate();
# let signed: nostr::prelude::Event =
#     EventBuilder::new(Kind::TextNote, "hello").finalize(&keys).unwrap();
# let event: Event = signed.into();
# let record = EventRecord::new(Arc::new(event), Default::default());
let events = Events::new(None);                                        // no cache wired up yet
let observation = events.observe(vec![Filter::new().kind(Kind::TextNote)], false, None);
events.update(record);                                  // observation.records() now reflects it
assert_eq!(observation.records().snapshot().len(), 1);
```

- `Events::new(cache: Option<Arc<dyn EventCache>>) -> Events` — builds the owner, optionally wired to
  one cache, and starts its expiry worker.
- `Events::shutdown(&self)` — stops accepting updates, closes every open observation's live signal
  (their last snapshot stays readable), and joins the expiry worker.
- `Events::add_source(&self, source: Arc<dyn Source>)` — adds a read-only source consulted by every
  future selection.
- `Events::update(&self, record: EventRecord)` — hands in one record from the outside. An ephemeral
  kind goes only to matching observations' occurrence queues; anything else is merged into direct
  records (subject to deletion/replacement rules) and pushed to the cache if one is configured.
- `Events::query(&self, filters: &[Filter], cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>) -> Vec<EventRecord>` —
  one-shot combined selection, newest event first (ties broken by ascending event id). Each filter's
  `limit` is applied only once every source's candidates are combined, not per source.
- `Events::count(&self, ...) -> u64` — same selection, just the count, ignoring each filter's `limit`.
- `Events::observe(&self, filters: Vec<Filter>, cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>) -> Observation` —
  opens a live view of the combined selection.
- `Observation::records(&self) -> Live<Arc<[EventRecord]>>` — the continuously updated matching set.
- `Observation::occurrences(&self) -> Occurrences` — the drained queue of ephemeral matches.
- `Observation::refilter(&self, filters: Vec<Filter>, cache: bool, admitted_relays: Option<BTreeSet<RelayUrl>>)` —
  changes this observation's filters/cache/admission in place.
- `Observation::close(&self)` — closes this observation's live signals early.
- `Occurrences::next(&self) -> Option<EventRecord>` — pops the oldest undrained ephemeral match.
- `Occurrences::changes(&self) -> Changes` — wakeup signal for new occurrences.

From `fava-event-model`, the shared vocabulary `fava-events` works with:

- `Event` — a Nostr event's fields. `sig` is `Option<Signature>` because a locally created event may
  not be signed yet.
- `EventRecord` — one event body (`Arc<Event>`) plus the relays it is known on: an absent relay is
  unknown, `None` means intended (not yet confirmed there), `Some(timestamp)` means observed there at
  that time.
- `Source` — the trait both the optional cache and anything added via `add_source` implement:
  `select(filters)` returns matching records, `support(names)` returns what this source knows about
  specific ids/coordinates even when their bodies don't match the filter.
- `Names` — the ids and coordinates a selection needs resolved, passed to `Source::support`.
- `Supporting` — the facts a `Source` returns for those names: bodies, relay facts, deletions, and
  newest-coordinate versions.
- `deletes(deletion, target) -> bool` — whether a NIP-09 deletion event applies to a given event.
- `supersedes(candidate, held) -> bool` — whether `candidate` is the newer version of the same
  replaceable/addressable coordinate as `held`.
- `expired(event, now) -> bool` — whether an event's NIP-40 expiration has passed.
- `matches_filter(event, filter) -> bool` — whether an event matches a NIP-01 filter, ignoring the
  filter's `limit`.

## What's not built yet

No production crate adds itself as a `Source` through `add_source`. The mechanism is implemented and
exercised by `fava-events`' own tests, but e.g. `fava-publications` is not wired in as a source today —
its admitted events reach `fava-events` only by being pushed through `update`, the same path relays
use, not by being read back out as a source.

Two things that might look like gaps are not: signature and id verification are the job of whoever
hands `fava-events` a record, not `fava-events` itself — it performs no validation on anything it is
given. And NIP-50 `search` is excluded entirely, by explicit decision, not an oversight; a relay that
sends a bad signature is flagged, if at all, by the receiver that caught it, never by `fava-events`.
