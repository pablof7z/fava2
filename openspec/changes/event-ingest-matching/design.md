## Context

`fava-events` owns verified accepted records and its filtered Watch. A Watch has
current state plus net changes; subscriptions consume those changes and add
relay execution state. `one-event-level` now owns the public reduction that
combines this accepted side with retained publication Events.

Most of this change is already implemented. The remaining work is measurement,
obsolete-store cleanup and final verification. This design records only the
shape that remains current.

## Goals / Non-Goals

**Goals:** make accepted ingest and observation scale with affected holders;
keep reader memory bounded; share identical work; expose coherent request and
relay state; measure end-to-end multiplexing.

**Non-goals:** define a second publication result path, own public Fava watch
semantics, or duplicate replacement, deletion, expiry and final-limit rules now
owned by `one-event-level`.

## Decisions

### 1. Accepted Watch is the accepted-side primitive

`Events::accept(events, source)` verifies each attributable copy, saves valid
records in input order and sends each resulting addition or removal to matching
Watches. Relay ingress bounds a batch so its head is not held behind an
unbounded burst.

Each Watch owns:

- an immutable current map of `EventId` to `EventRecord`;
- at most one net queued change per id since its last drain; and
- filters registered in the accepted-event matcher.

`drain()` returns the net changes and matching current map together. A stalled
Watch cannot delay acceptance or another Watch.

### 2. Matching indexes candidate Watches

A filter is filed under its ids, authors, kinds or tag values, or under the
unconstrained set when none exists. One accepted record probes those indexes,
deduplicates candidates and performs full NIP-01 matching only for them. Filters
that differ only by limit or time bounds share the reusable candidate check but
still apply their own complete predicate.

The index is an optimization only: differential tests compare it with a linear
scan. The accepted Watch continues to report non-matching removals caused by
replacement and deletion because the combined level needs them.

### 3. Refilter changes only the requested accepted space

Growing one set field queries only the added values; narrowing needs no store
query. Every refilter still ends at the same accepted current map as a fresh
Watch for the new filters. Final cross-owner limits and publication support
filters belong to `one-event-level`.

### 4. One combined subscription core consumes accepted changes

After `one-event-level`, the subscription core holds `EventRecord` results from
one combined opening. Accepted Watch additions and removals are incremental.
Only a Publications owner edge permits a publication rescan. Reading current
results shares the immutable value already built.

No accepted/publication distinction reaches a result, queue item or ordering
rule.

### 5. Identical observations share work

A private key includes every input that can change results or relay work:
filters, resolved `Scope` and `Sources`, route and relay request inputs, and the
identities of the accepted Events and Publications owners. Immutable equal
inputs may compare by value; mutable inputs compare by owner identity.

Creation is serialized so concurrent equal opens produce one core. Dropping the
last holder releases it.

### 6. Reader queues are bounded by current consequences

Each reader keeps at most one unread event transition per id. A later change or
removal replaces the unread transition for that id; an id that enters and leaves
before being read leaves no event item. Relay EOSE and CLOSED items are never
coalesced and retain order. A stalled reader neither delays delivery nor changes
what another reader observes.

### 7. Request and relay state change together

Applying a changed request updates the level inputs and resets execution state
for affected relay REQs in one core transition. Each REQ carries the request
generation that created it. Replies for obsolete generations are ignored. A
late reader receives the current EOSE or CLOSED state after current event
records.

### 8. Provenance is written only by its source

Facade acceptance records `Source::Local`. Relay sources enter only through
relay ingress. Public code cannot claim that a relay sent an Event.

### 9. Multiplexing is the performance contract

The fixtures measure fan-in, fan-out, observer latency, a stalled observer and
memory across shared and unshared observations. Measurements report accepted
matcher work separately from the combined-level reduction. Thresholds are
recorded from one unchanged tree; an old threshold never justifies restoring a
second state path.

## Risks / Trade-offs

- Candidate indexes add registration and refilter work to avoid work on every
  accepted Event. Differential tests guard equivalence.
- One unread transition per id intentionally drops intermediate states for a
  stalled reader; current state remains authoritative.
- Publication changes currently provide an owner edge, so that uncommon path
  rescans Publications. Accepted-only churn remains incremental.

## Migration Plan

1. Keep the landed accepted matcher, Watch, sharing, reader and request-state
   work.
2. Let `one-event-level` replace the old subscription reduction and facade
   observation wiring.
3. Run the remaining multiplexing and memory measures against the one level.
4. Remove references to deleted event-store crates and run all repository gates.
