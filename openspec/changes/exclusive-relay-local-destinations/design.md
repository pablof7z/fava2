## Context

See proposal.md for the user correction. Current source has three relevant facts:

- `crates/fava/src/lib.rs::relay_sources` adds `Source::Local` to every exclusive source set.
- `crates/fava-subscriptions/src/level.rs::PublicationOwner::current` projects retained events as local records and discards their destination information. `LevelIndex::install_merged` performs admission before replacement, deletion and limit reduction.
- `PublicationState::destinations` in `fava-publications` exposes the durable acquired relay set. Destinations accumulate; a route losing a relay does not retract retained delivery intent. Publication state and its existing revision/change signal own that fact.

The older OpenSpec requirement excludes every queued local record and says exclusivity does not constrain writes. Current code and `docs/specs/scope.md` instead admit all local records and intersect write destinations. This proposal corrects read membership and preserves the current write contract.

## Goals / Non-Goals

**Goals:** One admission rule over the shared event level, derived from existing publication intent and actual accepted-event provenance. Destination-only changes must reach active reads.

**Non-Goals:** New relay-source variants, stored destination provenance, new publication retention rules, observed-only queries, or changes to group helpers.

## Decisions

### A1. Publications keeps ownership of delivery intent

Subscriptions derives per-event destination membership from the publication snapshot it already reads. Preserve actual `EventRecord` sources; carry destination sets separately in the internal publication-level projection. Union destinations for duplicate event IDs rather than retaining only the first publication's destinations. This projection is derived state, not a second mutable destination owner.

Putting destinations into `Source::Relay` would falsely assert a relay observation. Persisting them in Events would duplicate publication state and leave stale membership. Asking consumers to join publications would violate the shared query contract.

### A2. Admit by provenance or intended destination

Remove the facade's blanket `Source::Local` allowance under exclusivity. In the shared level, admit an event if an allowed actual relay source exists or its derived publication destinations intersect the allowed relay set. No exclusive set retains the existing unrestricted path. Apply admission before the level's replacement/deletion/expiry/limit reduction so an excluded newer local version does not hide a qualifying older version.

Bare `Fava::accept` supplies no intended destination and therefore does not qualify on local provenance alone. A routed publication with no acquired destinations waits until a matching destination exists. These follow directly from the user's "only qualify" constraint; no destination is guessed from a reader's scope.

### A3. Destination revisions affect membership

Include destination membership in publication-level equality and affected-event detection. The current `refresh_publications` records-equality shortcut ignores destination-only changes. It must skip work only when both event records and membership are unchanged, and reevaluate affected IDs when membership changes. Unchanged publication bodies do not require rebuilding accepted-event support filters. Queries and counts read current membership through the same level; observers receive owner change wakes. No timer or second relay task is added.

### A4. Existing retained lifecycle determines visibility duration

Use the durable acquired destination set, not current route output or relay answers. Signing, local acceptance, failure, stopping and relay acknowledgement do not retract retained intent. Reopening the publication store recovers membership from the same retained destinations. If a record ceases to be retained through an existing owner transition, its intent contribution disappears; actual accepted relay provenance can still qualify it. No new removal operation is proposed.

## Risks / Trade-offs

- [Destination-only transitions silently skipped] → Include membership in equality and incremental dirty-ID handling; verify a fresh and already-open observer against the same owner revision.
- [Intended delivery mistaken for relay receipt] → Keep `Source::Relay` exclusively actual provenance; use internal membership alongside it.
- [Duplicate event publications lose destinations] → Union by event ID and return one event-level result.
- [Excluding a replacement after winner selection hides a valid older event] → Admission precedes existing reduction, with a regression case where the newer publication targets another relay.

## Migration Plan

Change the projection, shared admission and facade delegation together. Update affected scope/subscription/publication documentation and replace assertions of blanket local admission. There are no external consumers, migration layer, compatibility alias or feature flag. This proposal changes planning artifacts only; implementation requires a later apply request.
