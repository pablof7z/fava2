# Observations

`fava-observations` maintains live filtered event views. [Events](events.md) owns event knowledge;
[Subscriptions](subscriptions.md) owns relay demand; [Event store](event-store.md) owns stored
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

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Corrects the proposed Events output destination from
Subscriptions to Observations.

> … when seeding, fava-observations asks fava-events for events matching the requested filter, fava-events retrieves from the event cache and the publications. … Yes, fava-observations can own the last matching and final selection. KISS; none of this needs to be 100% perfect: simplicity is preferrable.

2026-10-17 12:43 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. The cache owns visibility of received records regardless of
disk-flush timing; small seeding races do not justify coordination outside the cache.

> Implement the plan.

2026-10-17 19:53 UTC, Codex session `01a14395-48ee-7860-adb6-e985684bd03c`. Authorizes the agreed event-flow implementation; exact Rust
interfaces and internal indexes remain agent design decisions.

> Independent review recommends subscriptions/observations as representative pilot (real
> assembly/runtime needs), then facade. First Rustdoc paragraph should stand alone in UI; cover
> fields/type aliases/modules too. Reviewer found facade README hidden async function never
> called, so compilation alone doesn't prove those existing examples execute: prefer runnable,
> asserting real API usage when possible. Avoid multiplying Transport setup per item; meaningful
> examples at entry points, not boilerplate on trivial getters. Do not add lint
> enforcement/safety machinery or broad README restructuring. Keep public behavior unchanged;
> give exact scope for rest of work. Send pilot/progress when ready.

2026-10-18, Claude Code session `5aa93b28-0e5c-4235-bd6a-9fc6a9536b27`; exact UTC time
unavailable. *Adjacent* (verification, where the full request and its bundled sourced
requirements are quoted): this crate is named as the pilot pair's second half, after
`fava-subscriptions` and before `fava` (A8).

## Assumptions

- A1. Observations owns filters, held membership, final relay admission, ordering, limits and
  notification. Queries and counts use that same final selector; count ignores filter limits.
- A2. Incoming records are matched against registered predicates with the existing model matcher;
  no new filter-index framework is introduced. Supersession, deletion and expiry also find actual
  holders by event ID. Only affected views are reselected or notified; a removed limited result may
  reseed that affected view for a replacement candidate.
- A3. Exact-ID selection exempts the named body from supersession only. It does not exempt it
  from deletion or expiry, guarantee an archive, or change the cache adapter's retention policy.
- A4. Live records remain snapshots with change wakes; several updates can coalesce. Every kind,
  including ephemeral events, uses this surface. No arrival queue or separate occurrence API is
  introduced.
- A5. An observation asks Events for seeds, with its filters passed to the cache and unfinished
  Publications. It applies final selection to their combined ordinary records and event facts.
  Registration and seeding add no cross-owner barrier or replay protocol.
- A6. Relay work is optional per operation. The facade composes an observation with a
  Subscriptions-owned network demand handle when enabled; passive observations create no route
  or REQ. EOSE is relay
  progress, never a signal that matching or app consumption has finished.
- A7. The facade assembles callbacks between owners. Events has no dependency on the concrete
  Observations or Publications crates. The facade composes an observation with Subscriptions'
  network demand; neither lower owner imports the other.
- A8. **Per-symbol Rustdoc pilot, second of the pair (2026-10-18).** Every public item this crate
  exports — `Request` and its two variants, `Request::live`, `Seed`, `Observations` and its `new`,
  `receiver`, `observe`, `query` and `count`, and `Observation` and its `records`, `filters` and
  `close` (plus a one-line doc on each of `Request`'s three `From<_>` conversions) — carries its
  own `///` Rustdoc: a non-circular first paragraph that stands alone and, where a real call site
  exists to adapt one from, a `# Examples` doctest. `Observations::observe`'s doctest is adapted
  from this crate's own README "Using it" example (`crates/fava-observations/README.md:165-194`);
  `Observations::count`'s is adapted from the limit-ignoring assertion in
  `removal_refills_limit_and_unrelated_input_does_not_reseed`
  (`crates/fava-observations/src/lib.rs:767-786`); `Observation::close`'s is adapted from
  `live_filters_refilter_same_view_and_close_ends_signals`
  (`crates/fava-observations/src/lib.rs:840-860`), which also exercises `Request::live`'s
  refiltering; `Observations::query`'s is a simplified new scenario inspired by that method's use
  in `replacement_moves_tag_views_but_preserves_explicit_ids_per_filter`
  (`crates/fava-observations/src/lib.rs:727-766`) and in
  `removal_refills_limit_and_unrelated_input_does_not_reseed`, rewritten because both call sites
  thread a private `Source` test helper a doctest cannot import. `receiver`, `records`, `filters`
  and `Request::live` have no example of their own; each points to whichever of the four examples
  above already exercises it, per the 2026-10-18 independent review's instruction to build a given
  mock setup once, at its real entry point, not once per getter. `fava`'s assembly
  (`crates/fava/src/lib.rs`) is confirmed to construct `Observations` and call
  `observe`/`query`/`count` in the same shape these examples use, but is not itself a source:
  dependency direction runs from `fava` to `fava-observations`, not the other way, so this crate's
  own doctests can never call into `fava`. See [Verification](verification.md) A24 for the scope
  this satisfies, A25 for the rollout order (subscriptions → observations → fava → rest) and A26
  for the `fava` README gap this pilot does not repeat.

## Design

The app opens an observation through its scoped operation handle. Observations records its
filters, asks Events for matching seeds, performs final selection, and keeps that view live.
The required cache and unfinished Publications each match their own records. Events combines
event knowledge; it does not maintain another large filter matcher.

Events sends ordinary record changes and the facts that supersede, delete or expire records.
Observations finds views matching the incoming body and views already holding affected IDs,
then updates that set once. A view which follows current versions removes an older body even
when its replacement no longer matches. A view explicitly selecting that older ID retains it
when superseded. Same-ID signing and relay facts update the held record rather than adding a
second event. Limits apply after candidates are combined.

When relay work is enabled, the facade asks Subscriptions to retain the view's live filters and
resolved scope as network demand. Cached matches do not suppress that explicitly requested work. Changing live
filters updates both selection and network demand. The selected records and demand progress
remain independently observable; a sample creates no cross-owner transaction.

The view owns its held records. The facade's subscription holds that view and its separate
network demand handle; releasing the final retaining subscription handle releases both.
Exact-ID retention requires no global archive or storage pin API.
