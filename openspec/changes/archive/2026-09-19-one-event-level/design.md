## Context

See `proposal.md` — Why.

Today Publications retains `EventInput`, an optional signed Event,
`pending_projection`, progress and delivery facts. It separately derives
`Live<BTreeMap<EventId, Arc<UnsignedEvent>>>` through `unsigned_of`.
Subscriptions then keeps accepted and unsigned maps, exposes `Match::Signed`
and `Match::Unsigned`, and performs origin-aware matching. Fava query, count and
watch bypass that work and call accepted Events directly; subscribe alone sees
both. Publication acceptance clears `pending_projection`, while failure is
excluded by another condition.

The verified event store remains necessary: relay input and signed local input
must pass id and signature verification before accepted persistence. That fact
does not justify giving apps several event levels. Publication delivery also
outlives signing and acceptance, so execution progress cannot own visibility.

## Goals / Non-Goals

**Goals:**

- One observation opening and one `EventRecord` result shape for query, count,
  watch, subscribe, routers and protocol consumers.
- One retained Event shape for every publication from admission onward.
- Visibility derived only from retained event inputs and ordinary event rules,
  never publication progress.
- Delete the old concepts completely, including persisted fields, aliases,
  tests, documentation and superseded plans.

**Non-Goals:**

- Weakening verification before accepted-event persistence or relay-source
  attribution.
- Combining publication delivery progress with event sources.
- Keeping old publication-store wire compatibility.
- Optimising publication scans before their cost is measured.

## Decisions

### 1. Publication state retains one Event from admission

Admission resolves the author and missing `created_at`, finalizes the id, and
stores an Event. A builder uses the all-zero Schnorr signature; an input Event
is stored unchanged. `EventInput::Signed` is renamed `EventInput::Event`,
because signature validity is not an input-shape promise. Any all-zero Event
requires a configured signer at admission, exactly as a builder does. Signing
reconstructs an `EventBuilder` transiently from that Event's kind, tags, content
and fixed `created_at`, then uses the existing Accounts signing operation. The
returned whole Event must have the retained author, id and body; a mismatch is
a signing failure. On success the returned Event replaces the all-zero form.
The id cannot change because a Nostr event id excludes the signature.

Delete retained `EventInput`, optional materialized Event,
`pending_projection`, `WireInput`, `Unsigned`, and `unsigned_of`. A transient
`nostr::UnsignedEvent` inside the signing call is protocol input, not retained
state or an app-visible model.

Alternative rejected: retain builder and signed variants. That preserves two
shapes and makes every reader branch on signing progress.

Alternative rejected: keep `pending_projection` but force it true. A constant
persisted fact is dead state and still leaves the wrong question in the design.

### 2. Every retained publication is an unconditional local contributor

The publishing queue contributes its Event with `Source::Local` for the full
lifetime of the retained publication. Signing, acceptance, acceptance failure,
signing failure, relay answers, terminality, stop and ephemeral kind never add
or remove that contribution. Publications currently have no removal operation,
so admission makes this contribution durable across restart and permanent for
the retained store's lifetime.

A stopped publication therefore remains visible. `stop-publishing` keeps its
execution and terminality work but deletes projection cleanup. A failed local
deletion remains a local deletion while its publication remains retained; a
failed replaceable remains a coordinate candidate. A published ephemeral
remains current because Publications retains it, unlike a relay ephemeral that
no owner retains. This follows from trusting the caller and applying event
rules once to every retained input.

Alternative rejected: remove a contribution on acceptance or failure. That
recreates `pending_projection` under a lifecycle-derived spelling and makes
publication progress decide event truth.

Admission does not verify an app-supplied nonzero-signature Event. The caller
is trusted; an invalid supplied Event remains local intent, while accepted
storage and relay send still refuse it. An all-zero signature always means
signing remains to be done, whatever publish-call input shape supplied it. This
removes the input variant from retained state without adding an `is_builder`
replacement.

Alternative rejected: verify nonzero-signature inputs before admission. That creates a
second admission path and makes signature validity decide local visibility,
contrary to the one-level rule.

### 3. Public results are EventRecord, not Match

Delete `Match` entirely. `EventRecord` already contains the two facts an app
can act on: one Event and its sources. Its documentation changes from “stored
event” to “current event”; a queued publication has `Source::Local`. There is
no `is_signed` or `is_accepted`. Signature bytes answer whether the Event is
signed; publication progress answers what happened to a publish; sources answer
where the Event came from.

When accepted Events and Publications contribute the same id, the level emits
one record. The verified accepted-owner Event wins over the publication copy
and sources are united; this prevents a trusted but malformed local Event from
shadowing verified truth under a claimed id. With no accepted copy, the local
Event remains visible unchanged. Different ids never use origin as an ordering
term.

Alternative rejected: a struct containing EventRecord plus an origin boolean.
It preserves a distinction no observation rule may use and invites protocol
consumers to branch on it.

### 4. One observation opening serves all four operations

`fava-subscriptions` receives Publications as a required constructor input,
not through optional `with_unsigned` wiring. `Subscriptions` remains
non-generic: its generic constructor erases `Publications<P>` behind one private
read-and-change trait, so the publication store type does not spread through
subscription results.

Its one opening primitive:

1. registers the Publications owner change edge;
2. reads the retained publication Events needed to derive accepted support
   filters: each exact publication id, its unrestricted coordinate winner, and
   its author's retained NIP-09 deletions by id or coordinate;
3. opens a caller accepted-Events `Watch` over the requested filters with limits
   and source admission removed, honoring the resolved cache setting;
4. opens a separate accepted-Events support `Watch` over the support filters,
   always including retained history and never contributing output by itself;
5. for each Publications edge raised while the watches open, rereads retained
   publication Events and refilters the support watch;
6. reads both accepted watches' current maps and drains edges and changes queued
   during the read;
7. incrementally applies accepted additions and removals, and after a later
   Publications edge refilters the support watch before recomputing publications;
8. returns one live current result; and
9. optionally retains route and relay demand.

The two internal accepted watches are one accepted-side input, not two public
result paths. The caller watch decides which accepted records may reach output;
the support watch supplies only verified equal-id bodies, coordinate winners and
deletions needed to reduce retained publications correctly. Keeping the support
watch historical is required when cache is false because `Watch::refilter`
deliberately performs no backfill on a history-disabled watch. fava-events has no
separate complete-level revision or owner signal. Accepted-watch removal items
carry deletion and replacement effects even when the causing Event does not
match the requested filters. Support records participate in equal-id precedence,
deletion and coordinate selection but reach output only through the caller watch
or an independently retained publication. The combined level owns the
nearest-expiration deadline. Removing limits before opening prevents a queued
winner or deletion from leaving the final limited result short.

Query and count retain their current inputs and `EventStoreError` result, but
obtain their value by opening without relay demand, reading current records and
dropping. Count first removes filter limits and then counts distinct ids. Watch
takes `impl Into<Request>` and returns `Result<Subscription, SubscribeError>`;
`Vec<Filter>` already converts to Request, while public live filter fields let
an app or router change ids without another door. Watch always resolves this
Request with relay work and routing disabled, regardless of the Fava default
Scope. Subscribe resolves the same Request with its ordinary route and relay
demand. Fava no longer re-exports the accepted-event `Watch`. Built-in metadata routers
keep a public scoped handle with cache enabled and account and exclusive relays
cleared, then use its relay-free watch. RelayHints supplies its live ids input
through that handle, so it neither inherits app source defaults, opens an
accepted-only Watch, nor recursively consults itself as a router.

This is an edge-drained opening, not polling: accepted changes come from the
two watches and publication rereads occur only after its owner edge. Query and
count therefore cannot take a cross-owner snapshot through a separate path.

Alternative rejected: keep direct Fava query/count/watch delegation to Events
and merge Publications only in subscribe. That is the current defect.

Alternative rejected: add a third retained copy of the complete level. It
creates another mutable authority and restart reconciliation.

### 5. One reduction applies to every origin and every caller

The opening reduces owner facts in this order:

1. coalesce equal ids and unite sources;
2. apply resolved cache and source admission;
3. apply expiration, NIP-09 deletion, replaceable and addressable winner rules
   over the admitted records;
4. match filters;
5. order by Nostr Event order; and
6. apply each filter's limit.

Count uses the same reduction with limits removed. Queue and accepted origin
are never inputs to a rule. A zero-signature deletion therefore acts at step 3,
and a zero-signature replaceable competes by the same timestamp and id order.

Publication duplicates with one id coalesce before source admission. An
accepted relay copy can therefore add a relay source to the same local record;
`exclusive_relays` then admits or rejects the completed source set uniformly.
`cache = false` removes accepted history at opening but not the publishing
queue, because the queue is not cache history. Future accepted changes still
enter a retained watch or subscription.

### 6. General owner changes are enough

The level reads `Publications::current()` and follows its existing owner change
edge. It does not add a pending-only read or wake. A route, relay or request
edge may run the common synchronization pass even when no Event changed; its
level comparison is equal and emits nothing. No read occurs without an owner,
deadline, request, route or relay edge.

Accepted Events remain the verified store owner and contribute through their
existing filter watch, not an invented whole-owner edge. Fava's routers and
protocol crates continue calling Fava watch/subscription operations, so they
receive the same level as apps rather than an accepted-only exception.

### 7. Wire-writing helpers require a real signature

Observation accepts the all-zero local Event, but a protocol operation that
embeds or sends an Event requires a real signature. Rename the misleading
`AcceptedEventReference` to `EventTarget`; replies, comments and ordinary event
tags accept it and may therefore refer to a queued local Event. Reposting must
not serialize an all-zero or invalid target into kind-6 content, so
`RepostTarget::try_from(EventTarget)` verifies the target id and signature and
reports refusal. `repost` accepts only `RepostTarget`. Sending an ordinary
publication already waits for its own real signature and keeps that rule.

### 8. Superseded plans are deleted, not layered

`filtered-publication-events`, `event-match-payload`,
`unified-fava-event-observation` and `relayless-subscription-opening` are
replaced in full and their directories are removed. No task from them lands
independently. `stop-publishing` loses only
its projection-cleanup clauses. `event-ingest-matching` keeps its matcher,
sharing and cost work but replaces `current + unsigned` identity and
terminology with the one event level. `subscription-demand-composition` keeps
its relay-demand state and rebases its complete current-results requirement on
`EventRecord`; neither change owns a second event path.

## Risks / Trade-offs

- **[Local unsigned events can affect routing and protocol-derived values]** →
  This is deliberate: the caller is trusted, every queued publication is a
  local source, and internal consumers use the same level. Verification still
  gates accepted storage and relay provenance.
- **[A failed, stopped or ephemeral publication remains visible indefinitely]** →
  Its retained queue entry is still caller intent. Publications has no removal
  operation; permanent visibility is the direct, explicit consequence.
- **[General publication changes cause equal rereads]** → Accept the simple
  cost first; measure before introducing a narrower signal.
- **[All-zero signature is not a valid wire Event]** → It never crosses
  accepted storage or relay send. The real signature replaces it before either
  operation.
- **[Old persisted publication records no longer decode]** → This is a
  pre-release format; fail to open without rewriting bytes and require recreation.

## Migration Plan

1. Remove the four superseded active changes, reconcile and land
   `stop-publishing`, and reconcile the other overlapping active plans before
   code work starts. Stop if `Publication::stop` is not yet present.
2. Change the publication wire and in-memory state to one Event, with no legacy
   decoder or migration.
3. Replace Match and unsigned plumbing with EventRecord and the one opening.
4. Move every Fava operation and internal consumer to that opening, then delete
   the old doors and vocabulary.
5. Update canonical specs, docs, examples and benchmarks; run source sweeps
   proving no retired concept remains.
6. Recreate pre-release publication stores for tests and examples. Rollback
   requires the previous binary and a store created by that binary.
