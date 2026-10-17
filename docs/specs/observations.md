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
