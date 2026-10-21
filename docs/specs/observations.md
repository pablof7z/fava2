# fava-observations

`fava-observations` maintains live filtered event views. [fava-events](events.md) owns event knowledge;
[fava-subscriptions](subscriptions.md) owns relay demand; [fava-event-store](event-store.md) owns stored
matching reads and their visibility.

## Requested

> … the one thing we want to make sure is that if the observer used a specific filter like ids:[1] because it WANTS the event id 1 then, even though event id 1 is older it would not be replaced in the observer. …

2026-10-16 08:50 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The worked
example has an exact-ID view keep version 1, tag views lose a version when its replacement changes
the tag, and a kind view follow each version. Matching the previous body and tracking holders were
alternative mechanisms, not a selected algorithm.

> … fava-observations -> receives observation requests from the app, tracks them, (when appropriate) seeds the observation with matching events from the event cache, (when appropriate) notifies fava-subscriptions about the observation, receives event changes from fava-events and cross-references them with live observations, …

2026-10-17 11:26 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The user proposed the owner split, then clarified seeding and
delivery below.

> 1. yes, I mispoke there; changes go to fava-observations …

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Corrects the proposed fava-events output destination from
fava-subscriptions to fava-observations.

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The cache owns visibility of received records regardless of
disk-flush timing; small seeding races do not justify coordination outside the cache.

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
and rejects deletion-triggered refill. This replaces A2's earlier permission to reseed a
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

### Limits apply to the seed

> of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC message time
unavailable. This settles the previously open live-limit question: each supplied limit bounds
stored seed results, not later matching arrivals. EOSE remains relay progress rather than a
barrier before live delivery. The earlier rejection of deletion-triggered refill still holds.

## Assumptions

- A14. **Refilter preserves matching held bodies (derived from seed-only limits).** A live
  refilter rematches held bodies without applying a result-count limit, preserving those still
  eligible under the new filters, scope and resolved relationship decisions. Each supplied limit
  bounds the stored seed candidates read for the new filters; combining those candidates with
  surviving held bodies does not trim the union back to the seed limit. No refill is triggered
  by deletion.

- A13. **Seed-only limits (2026-10-21 user correction; implementation outstanding).** Each
  supplied filter limit bounds that filter's stored seed results. Matching live arrivals add
  beyond that count; they are neither rejected nor used to evict an older match merely because
  the seed limit was reached. Delivery is live before, at and after EOSE. Ordinary one-shot
  queries still apply each filter's limit; count ignores limits. A11's implemented continuous
  trimming is replaced by this correction.

- A12. **Event-only observation results (2026-10-21 user correction; implementation outstanding).**
  Observation results contain relevant event bodies. Relay associations remain cache-owned
  knowledge used for scoped admission. A relay contribution that changes neither selected events,
  their order nor their bodies does not change the published list. Same-ID signature updates and
  resolved replacement/deletion/expiry effects still update held events, including bodies held
  after cache eviction. The relay-information API and exact Rust result type remain unselected.
  Master `2f8d932` still exposes `Live<Arc<[EventRecord]>>` with relay maps; that implemented
  carrier is the shape this correction replaces, not authority for keeping it.

- A11. **Indexed routing and incremental membership (2026-10-21), implemented.** Registration
  anchors each prepared filter under one required constraint, using all its alternative values.
  IDs precede authors, then the smallest tag-value set, then kinds; unconstrained filters occupy
  the broad bucket. An arrival prepares tag values once, deduplicates candidate filter keys, and
  checks complete predicates with the shared model matcher. Held-ID/coordinate indexes route
  effects independently of incoming-body matches. Each filter owns its ordered selected IDs;
  the view publishes their union. Its implemented per-filter live trimming is replaced by A13;
  removal leaves its vacancy unfilled. Held version disposition survives unrelated arrivals and
  refilters, so an exact-ID-held replaced body cannot become current after source eviction.
  The implemented view shares one immutable `EventRecord` snapshot with its public live value; A12 replaces that
  relay-bearing output carrier. A14 preserves matching held bodies during refiltering. Interning,
  cross-arrival memoization and sharding remain deferred. Work counts, latency and allocation
  measurements are recorded in [Verification](verification.md).
  Each registration carries the view's private filter generation. A refilter installs its new
  routing before reading its seed while retaining the view transition; arrivals routed against
  an earlier generation recheck the current predicates under that transition, reusing the
  arrival's prepared tags. This keeps initial seed capture and concurrent refiltering coherent.

- A10. **Coherent source query (2026-10-20, metadata updated 2026-10-21), implemented.** The injected `Seed` closure may call
  `FavaEvents::query`, returning coherent records plus resolved replaced/removed IDs in `CacheRead`.
  fava-observations applies scope relay admission and one-shot selection with the same pure
  `fava_event_model::select_records` used by fava-events. A11 applies the matching, ordering and
  per-filter predicates incrementally to live membership; A13 limits only stored seeds.
  A9's direct held updates are implemented with the targeted metadata slice.

- A9. **Direct live updates, agent design choice (2026-10-20), implemented 2026-10-21.** Apply
  incoming resolved changes directly to held bodies instead of taking a full seed for each
  change. Initial seeds, one-shot reads and filter changes remain candidate-read paths;
  candidate-specific decisions replace broad `EventFacts`. fava-events-resolved author/target/
  coordinate effects must reach bodies retained after cache eviction. fava-observations applies
  those effects without interpreting NIP-09 input again. View-local event updates, admission and
  coalescing remain here. Explicit expiry removals use the same direct held-update mechanism;
  this is an agent mechanism choice, not an extension of the user's deletion-only ruling or
  a new product guarantee about expiry refill.

- A1. fava-observations owns filters, held membership, final relay admission, ordering, limits and
  notification. Seed and one-shot selection apply filter limits; live matching does not (A13).
  Count ignores filter limits.
- A2. Incoming records use A11's indexed registrations and prepared model matcher. Replacement, deletion and expiry also find actual
  holders by event ID. Only affected views are reselected or notified. Deletion removes the held
  result without fetching another event to refill a limit. The prior permission to reseed a
  limited result after deletion is replaced by the user's 2026-10-19 ruling.
- A3. Exact-ID selection exempts the named body from replacement only. It does not exempt it
  from deletion or expiry, guarantee an archive, or change the cache adapter's retention policy.
- A4. Live records remain snapshots with change wakes; several updates can coalesce. Every kind,
  including ephemeral events, uses this surface. No arrival queue or separate occurrence API is
  introduced. Coalescing work for the same observation belongs here and does not justify fava-events
  batching; no new chunking mechanism is selected by that owner ruling.
- A5. An observation obtains records through the supplied `Seed` closure, which delegates to
  fava-events' coherent query. fava-observations applies scope admission and its own live result
  selection. `CacheRead` supplies explicit replaced/removed decisions; live `EventChange.deletions`
  carries interpreted author-qualified targets and coordinate cutoffs (A9–A10).
  Registration and seeding add no cross-owner barrier or replay protocol.
- A6. Relay work is optional per operation. The facade composes an observation with a
  fava-subscriptions-owned network demand handle when enabled; passive observations create no route
  or REQ. EOSE is relay progress, never a gate for event delivery or a signal that matching or
  app consumption has finished.
- A7. The facade assembles callbacks between owners. fava-events receives its fava-publications
  dependency at construction and has no dependency on fava-observations. The facade composes an observation with fava-subscriptions'
  network demand; neither lower owner imports the other.
- A8. **Per-symbol Rustdoc pilot, second of the pair (2026-10-18).** Every public item this crate
  exports — `Request` and its two variants, `Request::live`, `Seed`, `FavaObservations` and its `new`,
  `receiver`, `observe`, `query` and `count`, and `Observation` and its `records`, `filters` and
  `close` (plus a one-line doc on each of `Request`'s three `From<_>` conversions) — carries its
  own `///` Rustdoc: a non-circular first paragraph that stands alone and, where a real call site
  exists to adapt one from, a `# Examples` doctest. `FavaObservations::observe`'s doctest is adapted
  from this crate's own README "Using it" example (`crates/fava-observations/README.md:165-194`);
  `FavaObservations::count`'s is adapted from the limit-ignoring assertion in
  `removal_refills_limit_and_unrelated_input_does_not_reseed`; `Observation::close`'s is adapted
  from `live_filters_refilter_same_view_and_close_ends_signals`, which also exercises
  `Request::live`'s refiltering; `FavaObservations::query`'s is a simplified new scenario inspired by
  that method's use in `replacement_moves_tag_views_but_preserves_explicit_ids_per_filter` and in
  `removal_refills_limit_and_unrelated_input_does_not_reseed`, rewritten because both call sites
  thread a private `Source` test helper a doctest cannot import. Every item with no example of its
  own points to whichever of these four already exercises it — a given mock setup is built once,
  at its real entry point, not once per getter (see [fava-subscriptions](subscriptions.md) A34). Every
  example uses only this
  crate's own public API (`fava_observations::{FavaObservations, Observation, Request, Seed}`) plus
  the test doubles its own signatures take; none adapts anything from `fava`'s assembly
  (`crates/fava/src/lib.rs`), which is confirmed to construct `FavaObservations` and call
  `observe`/`query`/`count` in the same shape these examples use. See
  [Verification](verification.md) A24 for the scope this satisfies, A25 for the rollout order
  (subscriptions → observations → fava → rest) and A26
  for the `fava` README gap this pilot does not repeat.
  The cited refill test names record the pilot's original example provenance, not a continuing
  refill requirement; deletion-triggered refill was rejected on 2026-10-19 (A2).

## Design

The app opens an observation through its scoped operation handle. fava-observations records its
filters, queries fava-events through the supplied closure, applies scoped admission and selection,
and keeps that view live. Its published result is a list of relevant event bodies; relay
associations are admission inputs, with provenance obtained through a separate mechanism whose
API remains unspecified (A12). The cache and fava-publications expose equivalent `query(filters)`
operations; fava-events combines their event knowledge into coherent records. One-shot queries
use the shared model selector; live views apply the same predicates and per-filter selection
rules incrementally. Registration indexes one required constraint per filter and every alternative
value for that constraint. Matching index entries are deduplicated before the full predicate check.
An event's searchable tags are prepared once for all those checks.

fava-events sends ordinary record changes and resolved replacement, deletion and expiry effects.
fava-observations finds views matching the incoming body and views already holding affected IDs,
then updates that set once. A view which follows current versions removes an older body even
when its replacement no longer matches. A view explicitly selecting that older ID retains it
when replaced. Same-ID signing updates the held event body rather than adding a second event.
Relay contributions update admission; they change the event list only when selection changes.
Each filter's limit applies to its stored seed results and ordinary one-shot query results after
candidates are combined. Later matching arrivals join the live view without a count cap, so a
view seeded with up to 20 can grow to 21 and beyond (A13). EOSE neither starts nor stops this
delivery.

Held event-ID and coordinate indexes route relationship effects even when the new body matches
no filter. Live changes apply directly to held records without a full seed read per arrival. fava-observations
may coalesce its own work. It matches fava-events-resolved deletion effects against held bodies even
after cache eviction; it does not load and reinterpret every deletion event. Explicit expiry
removals follow that same held-update mechanism (A9).

Deleting a held result does not trigger a cache read to fill the vacated place. If a view holds
20 events and one is deleted, it holds 19 after that deletion; the limit does not request a
replacement. Later matching arrivals still update the view normally. Initial seeding and live
filter changes retain their own seed path. A refilter keeps still-matching held bodies and adds
its limited seed candidates without capping their combined membership (A14). This deletion ruling
adds no policy for expiry.

When relay work is enabled, the facade asks fava-subscriptions to retain the view's live filters and
resolved scope as network demand. Cached matches do not suppress that explicitly requested work. Changing live
filters updates both selection and network demand. The selected records and demand progress
remain independently observable; a sample creates no cross-owner transaction.

The view owns its held records. The facade's subscription holds that view and its separate
network demand handle; releasing the final retaining subscription handle releases both.
Exact-ID retention requires no global archive or storage pin API.

Each filter retains its own ordered membership. Removing one event does not reuse an event
that another filter happens to retain to fill that vacancy. A held replaced body keeps that
disposition through refiltering; the exact-ID exception belongs to the active filter, not to the
body forever. The implementation and [burst measurements](../measurements/observation-burst.md)
cover indexed routing, broad-filter fanout, duplicate relay contributions and this retained state.
