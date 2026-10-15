# fava-events

`fava-events` is the one place that decides, for every incoming Nostr event, whether it is worth
keeping and who should see it. It does not talk to relays, does not know about storage formats, and
does not check signatures — those are other crates' jobs. For each event it decides one of: this is
new, this is a better version of something already held, this is a deletion, or this is a throwaway
(ephemeral) event shown once and never kept — then applies that decision to its own records and lets
every open observation recompute its result accordingly.

## What it owns

`Events` holds:

- **Direct records.** A map from event id to `EventRecord` (an event body plus the relays it has been
  seen on or is intended for), built entirely from what callers hand it through `update`. Alongside
  the records it keeps *support facts* that let it judge future input without re-deriving them: which
  deletions it has seen, and, per replaceable/addressable coordinate (e.g. "alice's profile"), the
  newest version known so far. Keeping these facts separately from the bodies means a deletion or a
  newer version is never forgotten even after the body it applies to has expired and been dropped.
- **Attached sources.** A plain list of read-only lookups added with `add_source`. Each one can be
  asked "what matches this filter" and "what do you know about these specific ids/coordinates", the
  same two questions `Events` asks itself. They are folded into every selection unconditionally, not
  behind any flag.
- **An optional cache.** At most one, given once when `Events` is built. Unlike the sources list,
  reading it is gated per call by a `cache: bool` the caller passes in — writing to it is not:
  `update` always persists an admitted, useful record to a configured cache regardless of that flag.
- **Every open observation**, for as long as something still holds a strong reference to it. `close`
  ends its live signals (the wakes stop; the last snapshot stays readable) without removing its
  bookkeeping right away; dropping the last handle to it lets `Events` prune that bookkeeping the
  next time it walks its observations — there's no separate unregistration call either way. Each
  observation also keeps its own cache snapshot, taken once when it opens or refilters and never
  reread after that: later updates and expiry can still retire records out of it, or add newly-seen
  deletion/newest-version facts to it, but it is never requeried.
- **The expiry worker and its one next deadline.** A single background thread sleeps until the
  earliest expiration time found across every open observation's current records, then wakes once to
  remove whatever has expired and refresh observations. There is one shared deadline rather than a
  timer per record.

`Events` is a cheap handle to clone — `fava` and `fava-subscriptions` each hold their own clone of the
same underlying owner rather than passing references around — plus a closed flag, set by `shutdown`,
that stops it from accepting more input.

## What changing state it exposes, and how crates react

`Events::observe(filters, cache, admitted_relays)` opens an `Observation`. `admitted_relays` controls
which records are visible by relay: `None` admits every record, `Some(set)` admits a record only if
one of the relays it is known on — intended or already observed — is in that set. Its cache snapshot
is taken before it registers; anything admitted while that cache read is still in flight is still
reflected in direct state by the time the observation's first result is computed, so it isn't lost.
Anything admitted after that first result is computed shows up on the observation's next refresh, the
same as any later change.

`Observation::records()` returns a `Live<Arc<[EventRecord]>>` — a live value (the primitive comes from
the shared `fava-live` crate) holding the combined, deduplicated, newest-version-only set of records
currently matching the observation's filters, drawn from direct records, every attached source, and
the observation's own cache snapshot (when cache is enabled). A new `update`, a new `add_source`, or a
record expiring makes every open observation recompute this set from direct records and attached
sources plus its already-taken cache snapshot — the cache itself is not re-read on these refreshes.

To react to it instead of polling it: call `records().changes()` for a wake-only cursor, then `await
cursor.changed()`. A wake means only "this may have changed, read `records().snapshot()` again" — it
carries no event itself, several changes can coalesce into one wake, and what you read back is always
the whole current matching set, never a per-event added/removed message. Get the cursor before
reading whatever snapshot you already have, so a change landing in between the two isn't missed.
Closing an observation, or `Events::shutdown`, leaves its last snapshot readable; only the wake stops.

Separately, `occurrences()` returns an `Occurrences` handle onto a drained queue of transient matches
— events of an ephemeral kind, shown once and never retained. Before an ephemeral record is checked
against each open observation's filters, `Events` first merges in whatever its attached sources (not
the cache) know about that same event id, so an occurrence is judged against the same combined
body/relay facts a retained record would be; the same `admitted_relays` rule then applies. `next()`
pops the oldest undrained occurrence; `changes()` gives the same kind of wake-only signal as above.

`fava-subscriptions` is the one crate that calls `Events::observe`. `Subscriptions::subscribe` opens
one observation per app-level subscription, passing the app's resolved filters, cache choice and relay
admission. The resulting `Subscription`'s own `records()`/`occurrences()` are that same observation's
live values — the app reads `fava-events`' live view directly, with no translation in between. Each
returned live value keeps its own registration alive on its own account, even past the `Subscription`
handle being dropped, until that value itself is dropped or the producer closes; the app doesn't need
to keep the `Subscription` around just to keep reading it. When the app's request or routing changes,
`fava-subscriptions` calls `observation.refilter(...)` to swap the filters (and cache/admission) in
place rather than opening a new observation.

No other crate reads `Events::observe` or touches an `Observation` directly — routers and other
callers only ever reach this through `Scoped::subscribe` (reached via `Fava::scoped(scope)`), which is
backed by `fava-subscriptions`.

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

`add_source` is the general extension point for any other read-only crate: anything implementing
`Source` can be added so its records and support facts are folded into every selection. It is an
agreed part of the contract with no production user today — every current call to it lives inside
`fava-events`' own tests — which is unused capacity, not missing work.

`fava-relay` and `fava-publications` reach `fava-events` a different way, by design: they push full
`EventRecord`s in and are never read back out as a `Source`. Each hands the same callback
(`RecordSink`, given to every `Relay` and to `Publications` by `fava`'s assembly code) one record at a
time, and that callback only enqueues the record onto a channel. A thread owned by `fava` drains that
channel and calls `Events::update` once per record, in the order records were enqueued — so a relay
receive or a publish call returning does not itself put the record into `fava-events`. Delivery
happens asynchronously, one record at a time, in enqueue order, with no bound on when, and no
guarantee it happens only after the enqueueing call has returned.
`fava-publications` specifically never becomes a `Source`: a publication can push the same event
through this path twice, once unsigned (`Event.sig: None`) when it is first queued and again once it
is signed, and `fava-events` merges the two by event id — a later body with a signature replaces an
earlier one without it — so the signed body is what every observation ends up holding once it
arrives.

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

**Building, feeding, and stopping it.** `Events::new(cache: Option<Arc<dyn EventCache>>)` builds the
owner, optionally wired to one cache, and starts its expiry worker. `add_source(source: Arc<dyn
Source>)` attaches a read-only lookup consulted by every future selection. `update(record:
EventRecord)` hands in one record: an ephemeral kind goes only to matching observations' occurrence
queues; anything else is merged into direct records (subject to the deletion/replacement rules above)
and pushed to the cache if one is configured. `shutdown()` stops accepting updates, closes every open
observation's live signal (their last snapshot stays readable), and joins the expiry worker.

**Reading a one-shot snapshot.** `query(filters: &[Filter], cache: bool, admitted_relays:
Option<BTreeSet<RelayUrl>>) -> Vec<EventRecord>` is the combined selection described above, newest
event first (ties broken by ascending event id); each filter's `limit` applies only once every
source's candidates are combined, never per source. `count(...) -> u64` is the same selection, just
its length, ignoring each filter's `limit` entirely.

**Watching it live.** `observe(filters: Vec<Filter>, cache: bool, admitted_relays:
Option<BTreeSet<RelayUrl>>) -> Observation` opens the live view described above. On `Observation`:
`records()` is the live matching set, `occurrences()` the drained ephemeral queue, `refilter(filters,
cache, admitted_relays)` changes what it's watching in place, and `close()` ends it early. On
`Occurrences`: `next() -> Option<EventRecord>` pops the oldest undrained match, `changes()` gives the
same wake-only signal as `records()`.

**Shared vocabulary (`fava-event-model`).** `Event` is a Nostr event's fields, with `sig:
Option<Signature>` because a locally created event may not be signed yet. `EventRecord` pairs an
event body with the relays it's known on: an absent relay is unknown, `None` means intended,
`Some(timestamp)` means observed at that time. `Source` is the trait both the cache and anything
added via `add_source` implement — `select(filters)` for matching records, `support(names)` for what
it separately knows about specific ids/coordinates. `Names` and `Supporting` are the question and
answer shape `support` uses: which ids/coordinates to resolve, and the bodies, relay facts, deletions
and newest-coordinate versions found for them. `deletes`, `supersedes`, `expired`, and `matches_filter`
are the free functions those decisions are built from: whether a NIP-09 deletion applies, whether one
version supersedes another, whether a NIP-40 expiration has passed, and whether an event matches a
NIP-01 filter (ignoring its `limit`).

## What's not built yet

Everything described above, as described, is built. One interface detail stays genuinely open:
`update` takes exactly one record at a time today; whether the finished input call should also take a
batch is unsettled, not decided either way — the current one-record shape and the code sample above
are the current shape, not a promise that this is the final interface.

A few things that could look like gaps are deliberate boundaries instead: signature and id
verification are the job of whoever hands `fava-events` a record, not `fava-events` itself — it
performs no validation on anything it's given. NIP-50 `search` is excluded entirely, by explicit
decision: `fava-subscriptions` clears it from every filter before `fava-events` ever sees one, and
`fava-events` itself never reads or interprets it. And a relay that sends a bad signature is flagged,
if at all, by the receiver that caught it, never by `fava-events`.
