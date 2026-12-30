# fava-observations

`fava-observations` maintains live filtered event views. [fava-events](events.md) owns event knowledge;
[fava-subscriptions](subscriptions.md) owns relay demand; [fava-event-store](event-store.md) owns stored
matching reads and their visibility.

## Requested

> … the one thing we want to make sure is that if the observer used a specific filter like ids:[1] because it WANTS the event id 1 then, even though event id 1 is older it would not be replaced in the observer. …

2026-10-16 08:50 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The worked
example has an exact-ID view keep version 1, tag views lose a version when its replacement changes
the tag, and a kind view follow each version. Matching the previous event and tracking holders were
alternative mechanisms, not a selected algorithm.

> … fava-observations -> receives observation requests from the app, tracks them, (when appropriate) seeds the observation with matching events from the event cache, (when appropriate) notifies fava-subscriptions about the observation, receives event changes from fava-events and cross-references them with live observations, …

2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The user proposed the owner split, then clarified backfilling and
delivery below. The quoted message says "seeds"; the term was renamed afterward (see
[Seeding renamed to backfilling](#seeding-renamed-to-backfilling)).

> 1. yes, I mispoke there; changes go to fava-observations …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Corrects the proposed fava-events output destination from
fava-subscriptions to fava-observations.

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The cache owns visibility of received records regardless of
disk-flush timing; small backfilling races do not justify coordination outside the cache.

> Implement the plan.

2026-10-17 19:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Authorizes the agreed event-flow implementation; exact Rust
interfaces and internal indexes remain agent design decisions.

> about removing the other scans; not sure what those are about: ""- Targeted cache lookups currently walk pending writes"? wdym? "- Affected observations reseed their results" -- why?

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Asks an agent to explain its scan and reseeding claims; this is not approval of a
replacement observation mechanism. [fava-event-store](event-store.md) quotes the complete message.

> … "Events has a separate possible reason to process chunks: several arrivals may affect the same observation" => sounds like that 's a reason for fava-observations to work in chunks
>
> … "an observation shows the newest 20 events; one is deleted; it needs to fetch number 21" => No, just leave it at 19. Just because we had 20 and then one of them is deleted shouldn't trigger adding more to reach the arbitrary 20. YAGNI.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. An agent suggested fava-events chunking for shared observation work and fetching the
next candidate after deletion. The user assigns observation-oriented chunking to fava-observations
and rejects deletion-triggered refill. This replaces A2's earlier permission to re-backfill a
limited result after deletion; it does not prevent later matching arrivals from joining the view.

> update the README of each crate you'll modify (it should represent the target of the design) as well as any docs that would need to be updated.

2026-10-20, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time
unavailable. Authorizes target documentation, not implementation. A9 distinguishes the agent's
direct-update mechanism from the user's deletion-only no-refill ruling.

> stop fucking calling fava-events "Events" ffs! it's called fucking fava-events! both the event cache and publications should expose an equivalent .query(filters) -- fava-core doesn't know shit about this; fava-events is the thing that makes sense of querying the different sources and providing a coherent list of the known events that match the provided filter.

2026-10-20, current Codex conversation; exact UTC time and session identifier unavailable.
This corrects source-query ownership, without moving the registry, relay admission or live
lifecycle from fava-observations. The user authorized the narrowed plan with “Implement the plan.”

### Type rename

An agent proposed renaming five owner types the way `Events` became `FavaEvents`, among them
`Observations` → `FavaObservations`. The user agreed:

> fix them via subagents

2026-10-21, current Codex conversation; exact session and time unavailable. The Rust type
`fava_observations::Observations` is now `fava_observations::FavaObservations`. This renames the
type only; behavior is unchanged.

### Optimized observation matching

> go ahead, both nonblock fava-events worker and replacing event facts -- do this via subagents; don't poll them, let them complete once they are done, I want to refine with you how fava-observations matches events with active observation filters; we need to ensure this is heavily optimized as this codepath will be hammered so we need some good clever optimizations, not just naively match what can be potential thousands of events per second (at bursts) coming in on the wire from relays with potentially hundreds/thousands of observers with different filters

> "against its current state"? how is the current state of fava-observations relevant to what we want to design?

An agent proposed updating this crate's README/spec, implementing indexed candidate routing,
prepared predicates and incremental views, measuring hundreds/thousands of observers with overlapping
and broad filters and duplicate relay arrivals, and deferring interning/memoization/sharding until
measurements warrant them. The user authorized that work:

> go ahead

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message times
unavailable. The desired outcomes and existing ownership boundaries govern the design; preserving
the prior scan is not a design constraint. A11 records the implementation choices.

### Event lists and relay associations

> 3. why are the relay-association map cloned? all each observation wants to know is the list of events that are relevant to it; if observation A has a scoped "give me events only from relay A" the relay<>event association including relay A is relevant to the fact that the event needs to be provided to the observation, but the relay where it's seen doesn't need to enter the observation list; if the app wants to show a "this event was seen on relays 1, 2, 3, and 4" a different mechanism should be used for this kind of thing

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable.
This corrects the observation result contract: relay associations determine admission rather than
being part of the published event list. A separate relay-information mechanism is required when
a consumer wants provenance; its API is not selected by this correction.

### Limits apply to the backfill

> of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. This settles the previously open live-limit question: each supplied limit bounds
stored backfill results, not later matching arrivals. EOSE remains relay progress rather than a
barrier before live delivery. The earlier rejection of deletion-triggered refill still holds.

### Seeding renamed to backfilling

> rename "seeding" to "backfilling"

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable. The
initial fill of an observation with matching events from fava-events is called backfilling
(a backfill) in code, READMEs and specs. Earlier user quotes keep their original word "seed".

### Event terminology

> agents keep referring to events as "event bodies"... I absolutely hate it; where the fuck is this "body" word coming from; I want to fucking obliterate it

2026-10-22, current Codex conversation; exact UTC time and session identifier unavailable.
The shared vocabulary is specified in [Product](product.md#event-terminology).

### Incremental event delivery

> "Newly opened observations or changed filters still need their first evaluation" => yes, we've already covered this with the fact that new observations ask fava-events for a backfill/seeding of what's already there!
>
> "Signature changes" => this doesn't change anything in any observation matching; "which observations already have event X? ok, here is the newer version of event id X"
> "deletion and replacement also need their own handling." => "which observations have event X? it no longer exists, remove it. For replacements this other rule applies: I have this newer version of that coordinate; does this newer version match your filter? yes? then replace it with this event Y. no? then proceed with the deletion from your list"

> "That copying follows from complete, immutable, flat snapshots after every change" => I never asked for this fucking requirement! Who the fuck said that I wanted that?? Why all this hard stuff? why don't we we just tell the consumer "yo, this new event arrived", "yo, this event id x is deleted, remove it", I don't understand why we need to keep this fucking bullshit list and update it and move it and do all these hard things

> "Same body with a newer relay timestamp" => why on fuicking earth would fava-observations CARE about relay timestamp? fava-observerations should not even receive that information; it's something that *might* be useful for the event cache store to keep, and that's even maybe not that useful, but certainly it's not fucking something that the observations need to know/care about

An agent proposed incremental additions/updates/removals, held-ID dispatch, avoiding repeated
matching, timestamp-free inputs, consumer migration and renewed measurements. The user approved:

> go ahead

2026-10-22, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message times
unavailable. This replaces observation snapshot delivery, not the readable state-value contract
of fava-live. Exact-ID replacement and backfill-only limits still apply.

### One change per store step

> the observation change for a replaced event should set both, AddedOrUpdated(new_event), Removed(old_event_id)

> yes, the backfill is right like that

2026-10-28, Claude Code session; exact UTC time and session identifier unavailable. Changes the
2026-10-22 per-item delivery: a replacement is one change listing both, and the backfill is one
change. Recorded in A15.

### Observations hold event IDs

> "for observations holding events; I thought we had agreed that fava-observations was just going to communicate changes in the items, but that it wasn't going to hold the list of items; I think the only reason we were going to keep the list of events is so that we know to tell the consumer of fava-observations to add/replace/remove an item"

> "I think they should keep the event id, but I'm not sure; the "the cache evicted" scenario is a corner case that's not worth it unless we prove it's a problem"

> "yes, this is a vey niche case though, so would be ok to leave either for later; if it adds a lot of machinery for this check we can simply not fix that corner case. Pragmatism."

2026-10-23, Claude Code session `6f7b4939-1cfc-4c6b-9853-a082f046cdee`: the first quote at 11:46
UTC and the third at 12:00 in a forked side conversation (mid-turn), the second at 15:32 in the
main session, answering which of a shared `Arc` or a bare ID observations keep. The by-ID lookup
through fava-events that accompanies it is in [fava-events](events.md) A50. Recorded as A15 and
A9.

### Limits, relay admission and expiry in the cache's query

> the backfill should limit at 500 or something like that, and ideally it would be the cache direcetly sending the newest it has so, if the cache supports sorting via an index, we can benefit from that.

> an explicit limit wins over a hard cap

> the limit should not be applied by fava-observation, it should be applied by the event cache store instead of by the consumer of it

> it's ok for the event cache to return less on these cases; doesn't need to be perfect -- it should not send invalid events that don't match because of expiration/wrong relays, but the event cache's query is not a hard guarantee that if you ask for x and you get < x that there are no more events. that said, yes, event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?), and yes, the event cache should be told the relays, but the event cache sqlite adapter shouldn't do an expensive join; it should simply return less events.

2026-10-28, Claude Code session; exact UTC times and session identifier unavailable. Recorded as
[fava-event-store](event-store.md) A49; the observation side is [fava-observations](observations.md)
A13–A15.

### A filter field fed by a live set

> feed = Feed::new(fava.subscribe({ kinds:[1], authors: follows))

2026-11-02, Claude Code session; exact id and UTC time unavailable, after "that's a lot of
boilerplate... I wish it were something more like". `follows` there is a live set of keys. The full
message is quoted in [Protocols](protocols.md#composing-protocol-values).

> live authors and kinds fields? why isn't the whole filter live?

2026-11-02, same session, on reading a proposal that gave `LiveFilter` only `authors` and `kinds`
setters.

> why either a fixed value or a live value? why not always a live value only? is there a cost to supporting the ability to change filter live that I'm not understanding?

2026-11-02, same session, on reading the next revision, whose setters took "either the value or a
`Live` of it". Proposed answer to all three: A17.

### A filter the app changes later

> can't I just do something like
>
> let current_accounts_follows = follows(....)
> let filter = Filter::new().kinds(1).authors(current_account_follows)
> let feed = Feed:new([fava.subscribe(filter)])
>
> and later do
>
> filter.kinds([1, 30023])
>
> and feed automatically becomes correct?

2026-11-02, Claude Code session; exact id and UTC time unavailable. A question, in pseudocode. An
agent answered that it could be: the filter a shared handle whose fields are writable values,
setters on `&self`, a setter given a `Live` binding its field and a plain value replacing it,
`subscribe` taking `&filter`, the app-facing type named `Filter` and the one-instant filter
renamed; it named the cost as one task per subscription. Proposed answer: A17. *Adjacent*
([fava-feed](feed.md)): how a feed takes the change is fava-feed A20.

### Filter types apps see

> why do we need this FilterSnapshot thing at all? and FilterInput::live? why are tehre so many *Filter* symbols???

2026-11-03 12:18, Claude Code session `8979242c-16f9-46aa-adb1-f6c34aadbb7b`. Asked on seeing
`Filter`, `FilterSnapshot`, `FilterInput` and `FilterInput::live` on `master`. An agent answered
that apps should see only `Filter`, `FilterSnapshot` staying as internal plumbing, and that
`FilterInput` and `FilterInput::live` should leave what `fava` exposes to apps, `fava-feed`
reaching its page lists through a lower-level door; the user answered "go" (12:21, same session).
*Adjacent* ([fava](fava.md), [fava-feed](feed.md)). A18.

> "- None. Alice's feed asks relay A for older notes from Bob. She unfollows Bob, and routing no longer sends anything to relay A. Relay A's list becomes empty, and the page asks nothing." => wouldn't that mean then that fava-feed or fava-subscriptions (whichever owns this); would then just close the subscription to relay A?

2026-11-03 12:56, same session. Quoting an agent's example of a `fava-feed` page whose list of
filters becomes empty, given as a reason a page needs a list whose length changes. *Adjacent*
([fava-feed](feed.md)): the feed already stops such a page (fava-feed A9). A18.

> ah yeah, that's fine -- incidentally; is there a special limit at 2 filters in a subvscription in some way or what you're saying is that it can't grow? i.e. it can have 5, it just can't grow to 6?

2026-11-03 13:06, same session. An agent had said that `fava.subscribe([a, b])` cannot grow into
`[a, b, c]`, while a live field such as `.hashtags(live_tags)` covers a set that grows; the user
accepted it. A18.

> do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava (sub1) { kinds:[3], authors: ... } is a subscription that remains open and signals when it's value changes (sub2) { kinds:[1], authors: .... } is a subscription that reacts when the sub1 value changes so basically I would log in, a subscription starts and remains open pulling the kind:3 of that pubkey and mapping it to the p tags basically so sub2 is a kinds:[1] and authors has all the pubkeys tagged in the kind:3 retrieved

> this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!

2026-11-03, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is unavailable. The first message asks for a
subscription whose filter field is another subscription's mapped, live result; the second puts the
mechanism at the primitive level, with `fava-follows` as a DSL over it. The fold of an observation's events to values is `mapped`, here (A19).

### A nicer surface for composed subscriptions

> the thing `reposted` has, what type is that; would that type have any way of telling us stuff like "event id x was tagged x times in the events I've seen", or "ids were tagged in this order" -- this would allow someone to decide how to sort the `feed` event, such that we could sort the resulting events by "most tagged" or "most recently tagged", etc etc

> 1. I need more explanation about what you are proposing for the "tally" 2. an agent is removing `Kind` type; I want just .kinds(6) or kinds(KIND_TEXT_NOTE) 3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors) 4. perhaps a way to do the "tally" thing would be to have other functions besides flat_map like .sorted_flat_map(tagged_events, "chronollogical") or .sorted_flat_map(hashtags, "count")

> these proposal lgtm

2026-11-04, Claude Code session `8e21731b-60c2-40e5-b578-f0480060d412`; the time of day is
unavailable. The first asks what the mapped result is and whether it can say how often and in what
order values were named; the second answers an agent's proposal of a tally (point 4 is an idea,
"perhaps"); the third approves the agent's answer, `.flat_map(f).sorted(By::Count|Newest|Oldest)`.
*Adjacent*: the fold from an observation's events to values is `mapped`, here (A22). The whole
exchange, with the ledger's other words, is in
[fava](fava.md#a-nicer-surface-for-composed-subscriptions).

### Peeking at the subscriptions the app opened

> things I thing we should be able to peek
>
> * total events in event store
> * total connections and subscriptions
> * total known relays
>
> we don't need live values if it's hard or has perfromance implications

2026-11-02. Asked on 2026-11-06 whether "subscriptions" means REQs on the wire, subscriptions the
app opened, or both, he answered "1. both, depends on the context". The app-opened count is this
crate's: it holds one observation for each subscription (A23). The rest is
[fava](fava.md#peeking-at-totals).

### Relay-specific current versions

> Preserve each relay’s version

> let's agree on what the right design for that fix is; don't yolo/hack it

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The first answers the same-author/kind/d case, t1 only on relay A and newer t2 only
on B: an A-only read must retain A's version. Ordinary unscoped reads remain globally current.
The generic design and selection for a read restricted to several relays need agreement before
implementation. Observation delivery must agree with cached reads while replacement ranking
stays with `fava-events` ([fava-events](events.md) A58, [Protocols](protocols.md) A17).

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message time
unavailable. Temporarily defers the preceding relay-specific metadata requirement. The reviewed
proposal is retained in
[Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).
Observation replacement remains unchanged; current-coordinate events are selected by event
date, not relay arrival order. The temporary metadata-view winner was then clarified below
([Protocols](protocols.md) A17).

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction changes "coordinate" to "filter". The user chooses latest
`created_at` through the ordinary filtered-query primitive and native generic selection/order.
The metadata helper composes that primitive; it does not give observations new ranking,
arrival-order or per-relay-history responsibilities ([Protocols](protocols.md) A17).

### Optimistic reads restricted to relays

> sounds good; let's do it at the event store shared cache in memory

2026-11-09, Codex session `01a1bfc8-1d8c-7c52-add0-189d074b9429`; exact UTC message time
unavailable. Approves the shared cache's temporary intended-relay associations; the full
request is in [fava-event-store](event-store.md#optimistic-reads-restricted-to-relays).
Observation results still contain plain events. Live admission must follow intended-relay
changes, including removals, just as a newly opened read does.

### Fallible one-shot queries and infallible live observations (2026-12-03)

> yeah, a reading error can return a result; sounds better for clients too, right?

2026-12-03, current session (exact UTC time unavailable). *Adjacent*
([fava-event-store](event-store.md) A56, [fava](fava.md) A14): `FavaObservations::query` returns
`Result<Vec<Arc<Event>>, CacheError>`, while `FavaObservations::observe` stays infallible and
degrades gracefully to empty backfill on cache read error so live subscriptions and SwiftUI
bindings continue receiving online relay events (A26).

## Assumptions

- A27. **Per-view-epoch routing, filter-mask preparation, detached teardown, and bounded in-memory
  backpressure (2026-12-30; updates A11, A15, A16).**
  - **Per-view-epoch routing (`routing.rs`)**: Each relay-admission context tracks a monotonic
    `epoch` incremented only on `insert` into that context (not on `remove`), and each view records
    the epoch at which it was registered. The completion LRU stores `(EventId, context) ->
    completed_epoch` instead of clearing globally on every insert/remove: removing a view preserves
    all completed epochs, and inserting a new view in one context evaluates only views with
    `view.epoch > completed_epoch` in that context while leaving other contexts untouched.
  - **Filter-mask event preparation**: Routing computes the active `FilterTagMask` across pending
    contexts via `FilterIndex::tag_mask()` and builds `PreparedEvent::new_for_mask` instead of
    scanning every tag on every event. Backfill and rematch paths do the same against the view's
    own `FilterTagMask`.
  - **Detached O(1) teardown**: `Observation::close()` (and `Drop`) flips the closed flag,
    decrements the atomic `open()` counter, aborts any refilter task, wakes/cancels backpressure
    draining, closes `filters()`/`delivered()`/`state()`, and enqueues registry/routing/holder
    cleanup onto a background teardown worker that drains holder removals in bounded slices (64
    IDs per lock acquisition) without blocking the caller.
  - **Non-blocking admission & bounded in-memory drop-and-resync**: `ObservationChangeCallback`
    returns `ObservationAdmission` (`Accepted`, `Backpressured(Arc<Notify>)`, or `Closed`).
    Per the user's explicit choice ("The simpler version", no SQLite/disk spill), when a view is
    backpressured its pending mutations coalesce in a bounded in-memory buffer capped at
    `MAX_PENDING_CHANGES` (512) and drain asynchronously in slices of 16 on `Notify` wakeup so
    `deliver()` never stalls sibling views. If the bounded buffer overflows, pending changes are
    dropped and `Observation::state()` (`Live<ObservationState>`) transitions to
    `ObservationState::Incomplete { reason: IncompleteReason::BackpressureOverflow }` so the
    consumer knows to resync.

- A26. **`FilterIndex` delegation, `Result` on `query()`, and infallible `observe()` (2026-12-03;
  updates A11, A12).**
  - **Shared `FilterIndex` delegation**: `fava-observations`' per-scope routing table delegates
    inverted filter indexing to `fava_primitives::FilterIndex` via `matching_slots` (passing a
    skip predicate for already-held views and preserving matched filter slot indices), inheriting
    the `filter.matches_nothing()` empty-anchor fix ([fava-primitives](primitives.md) A26).
  - **Fallible one-shot `query()`**: `FavaObservations::query(filters, admitted_relays)` returns
    `Result<Vec<Arc<Event>>, CacheError>`, propagating `FavaEvents::query` errors directly to
    one-shot callers (`QueryBuilder::get`).
  - **Infallible `observe()`**: `FavaObservations::observe(...) -> Observation` remains infallible;
    if the cache read fails during initial backfill or a live refilter, the observation degrades
    gracefully to an empty backfill so live delivery from online relays keeps working undisturbed.

- A25. **Admission follows current publishing intentions (2026-11-09).** The shared cache
  admits a backfill using confirmed or current intended relays. Ordered intention changes from
  fava-events re-evaluate only the affected event and eligible observations. A new intended
  relay can add a matching nonholder; losing an intended relay can remove an exclusive holder
  unless another intended or confirmed relay still qualifies. A view remembers which held IDs
  already qualified through a confirmed relay, so cache eviction followed by an intention
  change does not withdraw that confirmed membership. This is an admission change,
  not a global deletion. Matching memo entries must not hide such a change. Output stays
  `ObservationChange` with events and removed IDs; observations acquire no publication
  lifecycle, destination registry or provenance list. Existing replacement, deletion, expiry
  and backfill-only limit rules remain.

- A24. **Deferred: relay-specific current selection (2026-11-09).** The user deferred
  separate relay metadata versions after reviewing the generic proposal. The existing global
  `replaces` behavior (A9) remains unchanged. Observation membership remains event IDs;
  observations add no per-view provenance map, replacement ranking or event history. The
  alternative is preserved in
  [Deferred relay-specific current versions](../notes/relay-specific-current-versions.md).

- A22. **`mapped` also says how often and when each value was named (2026-11-04, the user's words
  above, [fava](fava.md) A47).** `mapped(f)` returns a `Mapped { on_change, values, seen }`:
  `values` is the set of A19, and `seen` is a `Live<BTreeMap<V, Seen>>` of what the selected events
  say about each value. `Seen { events, newest, oldest }`: how many selected events name the value
  (an event that names it twice counts once, so `f`'s values are de-duplicated per event), and the
  `created_at` of the newest and of the oldest of them held now. `By` is `Count`, `Newest` or
  `Oldest`; `By::order(&seen)` lists the entries most events first, newest first or oldest first,
  ties going to the value's own order. The fold keeps each event's `created_at` beside its values
  (8 bytes per event) and sets a second version on every change that adds or removes an event, so
  `values` still wakes its readers only when the set changes. `seen` is derived: one pass over the
  held (event, value) pairs when it is read after a change, O(pairs log values), and nothing for a
  query nobody reads. Removing an event needs no bookkeeping: the next read finds the newest and
  oldest among the events still held. Not built: a per-value index of times kept current on every
  change (about 40 bytes per pair), which would remove the pass; the pass costs nothing until read.

- A21. **What a kind 3 with 1000 `p` tags costs, measured (2026-11-04, agent measurement).** Asked
  by Pablo 2026-09-15 (ledger 1187^914-921): matching an event against many observers, and a web of
  trust fetch of 1000 kind 3s with 1000 `p` tags each. The matcher hashes nothing: the index
  (`routing.rs`) is `BTreeMap`s, so each `p` tag costs one ordered string lookup (about 10
  comparisons at 1000 postings), not a hash. Per event: one `PreparedEvent::new` (inserts every tag
  value into a `BTreeSet<&str>`, once, only when some observer is eligible), one lookup per tag
  value (995 distinct of 1000), three lookups (id, author, kind), then one `PreparedEvent::matches`
  per candidate the lookups found. The only hashing per event is the id check in `fava-events`
  (one SHA-256 over the event's JSON, about 73 KB of tags, plus one Schnorr verification), paid
  for a relay event not already held, with or without observers.
  Measured with `match_cost` (release, 1000 distinct kind 3s, 1000 `p` tags drawn from a pool of
  100,000 keys; observers' keys drawn from the same pool). **The host load average was 420
  during the run, on a machine with 14 cores: absolute times are inflated by an unknown factor and
  totals include scheduler outliers. Medians are the figures to read; compare rows with each
  other, not with the burst report.**

  | observers | prepare p50 | match p50 | hits/event | full path p50 (relay) | full path p50 (no observers) |
  |---|---|---|---|---|---|
  | 5 (Pablo's example set) | 107 us | 9 us | 0 | 327 us | 148 us |
  | 1000, `#p` one random key | 107 us | 80 us | 9 | 393 us | 148 us |
  | 1000, `#p` fifty random keys | 112 us | 1316 us | 393 | 4186 us | 148 us |
  | 1000, mixed author / `#p` / `#e` / `#t` | 106 us | 44 us | 2 | 341 us | 148 us |
  | 1000, kind 3 (every observer matches) | 107 us | 111 us | 1000 | 846 us | 148 us |

  The full path is `FavaEvents::accept` of a relay event through id and signature check, SQLite
  write, routing and delivery, with a settle round trip per event. Locally published events skip the
  check (21 us p50 with no observers). The five observers of Pablo's example all match one event
  (asserted). Total for the 1000 lists, as measured under that load: routing alone 2.6 s (5 observers)
  to 5.6 s (1000 kind 3 observers), 33 s for the fifty-key set; full path 14 s to 60 s, against 2.5 s
  with no observers. The id and signature check alone took 2.3 s for the 1000 events, so it is
  most of the full path until the observers carry fifty keys each.

  **Hot spot: `mapped` over these lists, fixed.** Before, every change rebuilt the whole value set
  from the counts (`counts.keys().cloned().collect()`), compared it with the last one written, then
  `Live::map(BTreeSet::clone)` copied it again, so a change cost the size of the set, not the size
  of the change. Now `mapped` keeps the counts and a `flipped` set of the values that entered or
  left since the last announcement (a value that left and came back in one change cancels out).
  A change costs the values it moves; it bumps a unit `Value` only when `flipped` is not empty, so
  a republished identical list wakes nobody. The output is `Live::derived` from that unit value
  and copies the key set when a reader reads (one copy per read after a change; changes nobody
  reads in between cost no copy). Readers still get an `Arc<BTreeSet<V>>` snapshot, so the public
  type is unchanged; the price is one set copy per read, not per change.

  | `flat_map` over 1000 lists (1,000,000 keys, 99,994 distinct) | before | after |
  |---|---|---|
  | mapping function alone | 4.8 s | 4.0 s |
  | one backfill change | 9.5 s | 8.5 s |
  | 1000 live changes, total | 51 s | 6.8 s |
  | 1000 live changes, p50 per change | 2.7 ms (end of run) | 388 us |

  Both runs had a host load of about 400. The 1000-change total is now the mapping function
  (about 4 s) plus about 2.8 s of counting 1,000,000 keys. Second, smaller
  spot: with 1000 observers of fifty keys each, a kind 3 finds 393 candidates, and each runs
  `matches` over its fifty values: 1.3 ms of the 4.2 ms.
  Rerun: `tools/bazelw test -c opt //crates/fava-observations:tests --nocache_test_results
  --test_output=streamed --test_arg=match_cost --test_arg=--ignored --test_arg=--nocapture
  --test_arg=--test-threads=1` (about 5 minutes under load). Source: `tests/match_cost.rs`.

- A20. **An observation reports which filters its delivered changes are for, and skips a refilter
  to filters it already delivered (2026-11-04, [fava](fava.md) A43).** `Observation::delivered()`
  is a `Live<Option<Vec<FilterSnapshot>>>`: `None` while a refilter is delivering, then
  `Some(filters)` once its change has been delivered. `filters()` moves before the change and
  `delivered()` after it, and a refilter that changes nothing delivers nothing, so the set a
  callback fills cannot carry its filters by itself. `None` covers a key switched away and back
  while the first change is still being delivered; it is written after the `closed` check, so a
  view closed mid-refilter keeps its last `Some`. An arrival takes the same delivery lock, so it
  never runs while the marker is `None`. A set written synchronously inside the delivery
  (`mapped`) is therefore read with the marker of the filters it reflects; moving that write off
  the delivery would break that without any error. A refilter to filters equal to the committed
  and the delivered ones returns at once: no cache read, no wake. Both are delivery state, this
  crate's own.

- A19. **`mapped` folds an observation to values; `observe` and `query` take one-instant filters
  (2026-11-03, [fava](fava.md) A31, A32).** `fava_observations::mapped(f)` returns an `on_change`
  callback and a `Live<BTreeSet<V>>` (and A22's `seen`): the values `f` gives for the selected events, `f` running once
  per selected event, a value staying while at least one selected event gives it. A replacement
  removes the old event's values and adds the new one's in one change, and the set is written only
  when it differs from the last one written, so a republished list wakes nobody. It is a projection
  of membership, so it belongs here; `fava` uses it to turn a query's result into the values
  another filter's field takes. The crate's dependencies do not change. `observe(filters:
  Live<Vec<FilterSnapshot>>, admitted_relays, backfill, on_change)` and `query(&[FilterSnapshot],
  admitted_relays)` replace the versions that took `Filter`: the crate no longer folds the app's
  handle, because a handle's field can hold a query only `fava` can start.

- A18. **Apps name only `Filter`, and `FilterInput` is deleted (decided 2026-11-03 on the user's
  "go", his "close the subscription to relay A" and his "that's fine" to a fixed number of
  filters; built 2026-11-03).** What an app writes does not change: `fava.subscribe(&filter)`,
  `fava.subscribe([notes, replies])`, `fava.default().query(&filter).get()`. The signatures name
  only `Filter` ([fava](fava.md) A30):

  ```rust
  pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder;
  pub fn query(&self, filters: impl Into<Vec<Filter>>) -> QueryBuilder;
  pub fn with_filters(self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder;
  pub fn filters(&self) -> &[Filter];   // on SubscribeBuilder; replaces filter_input()
  ```

  - **The conversion.** `fava` implements `From<Filter>` and `From<&Filter>` for
    `Vec<Filter>`; the orphan rule allows both because `Filter` is local (checked with rustc,
    2026-11-03). `[Filter; N]` and `Vec<Filter>` convert by std's own impls. A subscription holds
    the number of filters it was given; each stays live. `FavaObservations::observe` takes a
    `Live<Vec<FilterSnapshot>>` and `FavaObservations::query` takes `&[FilterSnapshot]` (A19);
    `fava` folds the handles into that `Live` (today's `FilterInput::of`), and
    `Observation::filters()` still gives `fava-subscriptions` the value the observation applied. `FilterInput`, `FilterInput::live` and
    `FilterInput::filters()` are deleted.
  - **Why `fava-feed` needs no list whose length changes** ([fava-feed](feed.md) A21). A head is
    the caller's own `Filter`, so it follows every change with nothing moved. A page is a fixed
    list of `Filter`s built from its relay's request at the moment it starts; when that request
    changes, the feed replaces the page's observation by one over the new request, with the same
    `until` and `limit` and no relay work. Unlike a refilter (A14), a new observation holds
    nothing, so what it keeps of the old page is fava-feed A21's open decision. The empty request
    needs nothing: the feed already stops a page whose relay left (fava-feed A9), as the user
    expected. A request of two filters is real (fava-feed A21) and is a fixed list of two.
  - **Rejected: a `Filter` field that can be removed.** Nobody asked for it, and with heads riding
    the caller's handle and pages rebuilt, nothing needs it.
  - **Reading a filter's current value.** The REPL shows a `Filter` and a builder's filters as
    JSON ([End-to-end apps](e2e-apps.md) A99). With `FilterInput::filters()` gone, this crate has
    one public read, `snapshot(&Filter) -> FilterSnapshot`, now `fava::snapshot`: it reads, it opens
    nothing (a `LiveQuery` field reads as the empty set, [fava](fava.md) A36). Nothing else shows the REPL a filter's value
    (`Subscription` has no filter read; `Observation::filters()` needs a `FavaObservations` the
    REPL does not hold), and the REPL changes filters with setters, so it cannot keep a copy. A
    read on `Filter` itself would put `FilterSnapshot` in front of every app; no app asks for it.
  - `FilterSnapshot` stays in `fava-primitives` as the one-instant value; `fava` does not
    re-export it. An app still reads one in `RelayRequest::filters` (from
    `Subscription::requests()`): what was sent to a relay is one instant. That read is not a way
    to subscribe.
  - No app call builds a list whose length changes. The job A17 named for one, a filter per joined
    group, is one `Filter` whose tag field follows a live set:
    `Filter::new().kinds(kinds).custom_tags(h, joined)`, with `h` the `h` tag letter
    (`SingleLetterTag::from_char('h')`) and `joined` a `Live<BTreeSet<String>>`. It matches the
    same events; a `limit` then bounds the whole set, not each group.
  - This closes A17's open question on whether `FilterInput::live` stays public: it is deleted.
- A17. **The app's filter is a handle it can change later (proposed 2026-11-02, awaiting the
  user; built 2026-11-02 as [fava-scope](scope.md) build step 5).** The user asked for a marker in the filter, not a new door: "the goal was to have some
  kind of marker like authors: [$PEOPLE_I_FOLLOW] -- and $PEOPLE_I_FOLLOW would be a reactive value
  that recompiles the filter on changes" (2026-06-25, quoted in [Boundaries](boundaries.md));
  again `authors:[current-users-follows]` (2026-05-19), `fava.subscribe({ authors: [
  fava.session().currentPubkey() ] })` (2026-09-15), and on 2026-11-02 `{ kinds:[1], authors:
  follows }`, "why isn't the whole filter live?", "why not always a live value only?" and "later
  do filter.kinds([1, 30023]) and feed automatically becomes correct?".

  **The handle's specification moved to [fava](fava.md) A32 (2026-11-03).** `Filter` and `Values`
  are owned by `fava`: the handle, its setters, the `Values` input trait and its folding into one
  observation input. What the app's filter costs at run time follows; it is `observe`'s refilter
  and the relay path.

  **What a change costs at run time** (read from the code, not designed here). A setter takes the
  handle's lock, copies the field list and calls `Value::set`, which wakes every subscription built
  from the filter. `Value::set` does not compare, so setting an equal value still wakes them;
  refiltering then reads the cache once and sends nothing. When a field's value changes:
  1. `fava-observations` refilters (lib.rs, the task in `observe`). It reads the local cache once
     for the whole new filters and sends one `ObservationChange` with what entered and what left;
     held events that still match stay (A14).
  2. `fava-subscriptions` wakes on the observation's filters (lib.rs `subscribe`'s task). With
     routers, it asks for a new route for the whole new filters, so an author it has not seen
     before costs a kind-10002 lookup. Per relay:
     - a relay no longer wanted has its REQ released;
     - a relay still wanted with different filters has its `Req` moved by `Req::set_filters`.
  3. `fava-relay` plans that demand again ([Relays](relays.md) A53): the REQs already open on the
     relay that cover the new filter are referenced, and only the values none covers get a new
     REQ. A key that stays costs nothing; an added key is one small REQ; a removed key writes
     nothing, and its REQ closes once its last holder has left.
  4. The relay sends its stored matches for the newly written REQ only. `fava-events` drops the
     copies it already holds without verifying them again.

  A `fava-feed` source takes that path too and keeps the pages already loaded ([fava-feed](feed.md)
  A20).

  There is no REQ for "only the new author". Nothing collects several changes into one REQ apart
  from coalescing: several changes before the task reads give one wake (fava-live A11). No
  debounce was found in `fava-subscriptions` or `fava-relay` (searched `debounce` in
  `crates/*/src`: one comment in `fava-feed`, lib.rs:394). `accepted_staleness` skips relays
  whose recent check covers replaceable-kind authors (fava-subscriptions A40); nothing else
  narrows the new REQ. Whether a change should send only the difference is not proposed here: it
  is `fava-relay`'s and `fava-subscriptions`' design, and it applies equally to today's live
  inputs.

  **What a filter the app keeps costs.** Every input is live, and `observe` spawns its refilter
  task for every subscription whose input can still change.
  - A filter built inside the `subscribe(..)` argument and not kept, with plain values only, is
    folded and dropped there: its field list closes and the input reads closed. `observe` spawns
    no task for a closed input (`Live::is_closed`).
  - A filter the app keeps, or one with a field bound to a `Live`, can change: one waiting task per
    subscription built from it. A subscription that uses relays already has one
    (fava-subscriptions lib.rs:488), so it has two. A task waits on a `Changes` cursor and costs
    nothing while nothing changes.
  - A `fava-feed` page is built from plain values and has no waiting task; the feed replaces it
    when its relay's request changes ([fava-feed](feed.md) A21).
  - `fava-subscriptions` is unaffected: it follows the observation's own `filters()` value, never
    the app's input (`fava` lib.rs, `filters: observation.filters()`).

  fava-subscriptions A9–A10 describe a `LiveFilter` builder removed in the 2026-10-13 rewrite
  (commit `c11cde96`). It is not brought back: the handle takes its place.

- A15. **One change per store step (2026-10-28, replaces the 2026-10-22 per-item delivery).**
  `observe(filters, admitted_relays, on_change)` installs an `ObservationChangeCallback` before
  backfilling. Every store step reaches the callback as one `ObservationChange`: a struct with
  `added_or_updated: Items<Arc<Event>>` (newly selected events and same-ID signature upgrades) and
  `removed: Items<EventId>` (replaced, deleted, expired or refiltered out). The two lists share no
  ID, and no change is sent when both would be empty. An arriving event is one change with
  everything it replaces or deletes; a refilter is one change; the backfill is one change, sent
  synchronously before `observe` returns. `Items<T>` keeps its first item inline (`Option<T>` plus
  a `Vec<T>` for the rest), so a single new event or a replacement allocates nothing beyond the
  list. A consumer applies the whole change and publishes once, so it never holds neither the old
  nor the new version of a replaced event. There is no separate replace variant. Delivery is
  serialized per observation. Membership and holder indexes are committed before callbacks, which
  run outside membership and registry locks. Closing from a callback stops further delivery. The backfill's size
  is bounded by the cache's limits (A13).
  **Held state is IDs (2026-10-23, user-agreed; replaces the earlier rule that held state retained
  event Arcs).** An observation's state is its held event IDs and its filters, plus three subsets:
  replaced IDs, unsigned IDs (almost always empty, only the app's own publications), and IDs
  admitted through a confirmed relay. The last records only that view's confirmed membership,
  not a relay-provenance map or publication plan (A25). It keeps no event, no
  per-event filter justification and no list to update or move; it tells the consumer to add,
  replace or remove an item and keeps only enough to know which. Plus an ID holder index.
  Held signature updates and removals bypass predicates; ordinary repeated relay associations only test
  eligible nonholders. A held ID arriving signed while marked unsigned sends
  `AddedOrUpdated` once. Current intended-relay changes also re-evaluate held admission (A25).
  Callbacks still deliver `Arc<Event>`; the one copy of each event comes from `fava-events`
  ([fava-events](events.md) A50), so a backfill delivers the `Arc` another observation already
  holds.
  Accepted gap (user: unless we prove it's a problem): a held event the cache evicted and the app
  dropped cannot be author-checked by a later deletion of its ID, and is dropped at the next
  refilter because no holder has it.

- A16. **Bounded matching computation cache (2026-10-22 agent performance decision).** A private
  LRU retains at most 16,384 completed `(event ID, admission context)` evaluations. A context is
  an active complete admitted-relay set, or unrestricted admission; equal scopes share it. Relay
  postings find eligible contexts. Entries are recorded after all current candidates in a context
  are evaluated, including negative results. Registration, refilter and close invalidate them;
  the final registration releases its context and relay postings. Misses and eviction recompute
  matching; effects and held signature updates bypass the cache. Entries retain neither events
  nor per-event relay history. Completed contexts are checked before preparing tags.

- A14. **Refilter preserves matching held events (derived from backfill-only limits; fetch by ID
  2026-10-28).** A live refilter rematches held events without applying a result-count limit,
  preserving those still eligible under the new filters, scope and resolved relationship
  decisions. The cache bounds the backfill candidates read for the new filters (A13); combining
  them with surviving held events does not trim the union back to the backfill limit. A held ID
  the cache's limited read did not return is fetched by one `ids` query
  (`FilterSnapshot::new().ids(missed).limit(missed.len())`, no relay restriction: a held event was
  already admitted), so a held event older than the new limit window stays. A held ID that query
  does not return either (an ephemeral event, never stored, or one the cache evicted) is looked up
  with `FavaEvents::event` and rematched while any holder still has the event alive; otherwise it
  is dropped.

- A13. **Backfill-only limits (2026-10-21 user correction; implemented; applied by the cache
  2026-10-28).** Each supplied filter limit bounds that filter's stored backfill results. Matching
  live arrivals add beyond that count; they are neither rejected nor used to evict an older match
  merely because the backfill limit was reached. Ordinary one-shot queries apply each filter's
  limit too. fava-observations applies none of it: it passes the filters, limits included, to
  `FavaEvents::query`, and the cache applies each limit (500 when a filter has none; an explicit
  limit wins), selects the newest events, drops events seen on none of the observation's admitted
  relays and expired ones, and may return fewer than the limit
  ([fava-event-store](event-store.md) A49). The backfill is that answer, without counting, trimming
  or re-reading to fill a limit. An unlimited observation's backfill therefore holds at most 500
  events per filter.

- A12. **Event-only observation results (2026-10-21 user correction; implemented).**
  Observation results contain relevant events. Relay associations remain cache-owned
  knowledge used for scoped admission. A15 replaces immutable-array observation and subscription
  output with changes; one-shot queries return `Vec<Arc<Event>>`. Held
  state is event IDs and replacement disposition (A15), using prior admission
  under the observation's fixed scope; input relay URLs are consumed and discarded. The
  relay-information API remains unselected.

- A11. **Indexed routing and incremental membership (2026-10-21), implemented.** Registration
  anchors each prepared filter under one required constraint, using all its alternative values.
  IDs precede authors, then the smallest tag-value set, then kinds; unconstrained filters occupy
  the broad bucket. An arrival prepares tag values once, deduplicates candidate filter keys, and
  checks complete predicates with the shared model matcher. Held-ID indexes route
  effects independently of incoming-event matches. A15 delivers membership changes. The cache applies each filter's limit to the backfill (A13), while live additions
  grow without trimming. Held version disposition survives unrelated arrivals and
  refilters, so an exact-ID-held replaced event cannot become current after source eviction.
  A16 bounds repeated matching computation. Shared-predicate interning and sharding remain
  deferred. Work counts, latency and allocation
  measurements are recorded in [Verification](verification.md).
  Each registration carries the view's private filter generation. A refilter installs its new
  routing before reading its backfill while retaining the view transition; arrivals routed against
  an earlier generation recheck the current predicates under that transition, reusing the
  arrival's prepared tags. This keeps initial backfill capture and concurrent refiltering coherent.

- A10. **Coherent source query (2026-10-20, metadata updated 2026-10-21, direct call 2026-10-22), implemented.**
  fava-observations calls `FavaEvents::query` itself, per the user's 2026-10-17 ruling ("when
  seeding, fava-observations asks fava-events for events matching the requested filter … KISS"),
  receiving timestamp-free events with admission relay URLs (`Vec<EventWithRelays>`; the cache
  already selected versions and dropped deleted events, [fava-events](events.md) A48). No injected
  closure stands between them. A filter set mixing an `ids` filter with a broad one can admit a
  replaced version returned for the `ids` filter into the broad slot too; the user declined to
  handle that corner ("this is a vey niche case though").
  The cache applies relay admission and per-filter limits (A13). A11 applies the same predicates
  incrementally to live membership.
  A9's direct held updates are implemented with the targeted metadata slice.

- A9. **Direct live updates by resolved ID (2026-10-23, user-agreed design; replaces the
  2026-10-20 wording that sent raw author/target/coordinate effects).** Apply incoming resolved
  changes directly to held events instead of taking a full backfill for each change. Initial
  backfills, one-shot reads and filter changes remain candidate-read paths. fava-events
  resolves everything ([fava-events](events.md) A47); fava-observations applies `EventChange`
  by ID and has no authorship, NIP-09, coordinate or `created_at` logic and no `DeletionTarget`
  handling:
  - `deletes` removes each ID from every holder, exact-ID observations included.
  - `replaces` removes each ID from every holder unless one of that observation's `ids` filters
    names it. A held ID kept this way is marked replaced, so a later refilter matches it only
    through `ids` filters.
  - `event` with `superseded` is offered only to filters whose `ids` name it.
  - A current `event` (not `superseded`) whose ID an observation already holds as replaced is
    held by every matching filter again: a stopped replacement gave the version back
    ([fava-events](events.md) A49). `replaces` and `deletes` also drop the routing memo for those
    IDs, so a removed event that arrives again (a stopped publication a relay later confirms) is
    routed again.
  - An event matching an observation's mixed array of `ids` and broad filters is not handled
    specially (user: "this is a vey niche case though ... Pragmatism").
  Holders are found by event ID only; no coordinate index exists. A held event that the cache
  evicted and no holder has alive before its deletion is not reached (accepted corner case,
  fava-events A47, A50). View-local
  event updates, admission and coalescing remain here. That expiry removals leave no refill is an
  agent mechanism choice, not an extension of the user's deletion-only ruling or a product
  guarantee.

- A1. fava-observations owns one-instant filters (`FilterSnapshot`), held membership, live relay
  admission and notification; the app's live `Filter` and `Values` are `fava`'s ([fava](fava.md)
  A32). The
  cache applies backfill limits and relay admission to what it returns (A13).
- A2. Incoming records use A11's indexed registrations and prepared model matcher. Replacement, deletion and expiry also find actual
  holders by event ID. Only affected views are reselected or notified. Deletion removes the held
  result without fetching another event to refill a limit.
- A3. Exact-ID selection exempts the named event from replacement only. It does not exempt it
  from deletion or expiry, guarantee an archive, or change the cache adapter's retention policy.
- A4. A15's change handler is the observation output for all event kinds. Consumers retain or
  order events when their task needs that state. Observation-oriented coalescing belongs here;
  no new coalescing or fava-events batching policy is selected.
- A5. **Direct fava-events dependency (2026-10-22), implemented.** `FavaObservations::new(events)`
  takes the `FavaEvents` it observes, holds it strongly, and backfills every observation, one-shot
  query and live filter change with `events.query(filters)` (the user's ruling quoted under
  A10). The same constructor installs a weak change callback through `FavaEvents::on_change`,
  so fava-events reports resolved changes to the registry with no cycle. One `FavaObservations`
  exists per `FavaEvents` ([fava-events](events.md) A45). The query's events are already final (A10); live `EventChange` carries
  resolved `replaces` and `deletes` IDs (A9–A10).
  Registration and backfilling add no cross-owner barrier or replay protocol.
- A6. Relay work is optional per operation. The facade composes an observation with a
  fava-subscriptions-owned network demand handle when enabled; passive observations create no route
  or REQ. EOSE is relay progress, never a gate for event delivery or a signal that matching or
  app consumption has finished.
- A7. The facade assembles callbacks between owners. fava-events receives its fava-publications
  dependency at construction and has no dependency on fava-observations. fava-observations and
  fava-subscriptions do not import each other.
- A8. **Per-symbol Rustdoc pilot, second of the pair (2026-10-18; interfaces updated 2026-10-21).**
  Public `FilterInput` (deleted by A18), `FavaObservations` and `Observation` interfaces carry standalone
  Rustdoc. Examples exercise opening, resolved changes, one-change-per-step delivery, one-shot
  query, live filter changes and close through this crate's own interfaces over a real
  `FavaEvents` on an in-memory SQLite cache. Getters and constructors refer to the relevant entry-point
  example instead of repeating setup. README samples and those doctests compile through the
  crate's Bazel `doc` target. [Verification](verification.md) A24–A26 govern the broader rollout.
- A23. **How many observations are open (2026-11-06, agent decision, for "total ... subscriptions",
  quoted in Requested).** `FavaObservations::open(&self) -> usize` counts the observations
  `observe` returned that are neither closed nor dropped: the registry already holds one view for
  each and removes it on close. A plain read taken when called, with no new state. It counts every
  observation, so a live query or a filter field that starts its own subscription adds one. `fava`
  forwards it as `Fava::subscriptions_open()` ([fava](fava.md) A50). One observation is one
  subscription in this count; the REQs on the wire a subscription asks for are a separate count
  ([relays](relays.md) A64).

## Design

The app opens an observation through its scoped operation handle. `fava-observations` records its
filters, queries `fava-events` directly (A5) with its admitted relays, applies live matching,
and delivers relevant changes through the creation-time callback (A15). Relay
URLs are admission inputs; relay timestamps never enter `fava-observations`. Provenance uses a
separate mechanism whose API remains unspecified (A12). One-shot `FavaObservations::query` returns
`Result<Vec<Arc<Event>>, CacheError>` (A26); live `FavaObservations::observe` stays infallible
(degrading gracefully to empty backfill on cache read error, A26) and applies the same predicates
and resolved effects incrementally, with limits confined to backfill reads. Per-scope registration
delegates inverted filter indexing to `fava_primitives::FilterIndex` via `matching_slots` (A26).
Eligible admission contexts already evaluated for that event are skipped (A16). Otherwise the
event's searchable tags are prepared once for the remaining checks.

fava-events sends timestamp-free events with relay URLs and resolved replacement, deletion and
expiry effects. Held IDs route signature updates and removals without matching. Nonholders use
admission contexts and indexed predicates. An observation following current versions removes an older event even
when its replacement no longer matches. A view explicitly selecting that older ID retains it
when replaced. A new relay association can admit an event to an eligible nonholder; repeated
associations do not update a holder.
The cache applies each filter's limit to the stored backfill and one-shot query results
(A13); later matching arrivals join the live view without a count cap.

A held event-ID index routes `replaces` and `deletes` even when the new event matches no
filter. fava-observations may coalesce its own work. It applies fava-events-resolved IDs to
held events; it does not load or reinterpret any deletion event.

Deleting a held result does not trigger a cache read to fill the vacated place.

When relay work is enabled, the facade asks fava-subscriptions to retain the view's live filters and
resolved scope as network demand. Cached matches do not suppress that explicitly requested work. Changing live
filters updates both selection and network demand. Event changes and demand progress remain
independently observable.

The view owns its held records. The facade's subscription holds that view and its separate
network demand handle; releasing the final retaining subscription handle releases both.

A held replaced event keeps that disposition through refiltering; the exact-ID exception belongs
to the active filter, not to the event forever. The implementation and
[burst measurements](../measurements/observation-burst.md)
cover indexed routing, broad-filter fanout, duplicate relay contributions and this retained state.
