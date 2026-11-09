# Deferred proposal: current versions follow relay selection

Deferred on 2026-11-09. This preserves the independently reviewed proposal from the
`fava-simple-groups` restoration. It is not an approved or implemented change to generic event
selection.

The user first chose “Preserve each relay’s version” for the same-author/kind/d example,
older t1 only on A and newer t2 only on B, then required agreement on the design before
implementation. After reviewing the proposal, the user deferred it:

> lets make a note of all this and for now, move on without the ability to keep different versions of the metadata; latest relay to give us a metadata wins. For now.

2026-11-09, current Codex takeover conversation; exact session identifier and UTC message times
unavailable. The temporary metadata winner rule is separate from this deferred proposal.

The user subsequently clarified it:

> latest created_at wins; which is what fava-events serves us anyway, right? it shouldnt be up to the fava simple groups crate to choose since we are just asking for the coordinate of the metadata events, right?

> not the coordinate itself... the filter...

2026-11-09, same Codex takeover conversation; exact session identifier and UTC message times
unavailable. The immediate correction is from "coordinate" to "filter". The temporary rule is
latest `created_at`, using an ordinary filtered query and native generic selection/order.
Literal relay arrival order is not the chosen rule, and `fava-simple-groups` does not rank or
choose versions itself. Generic replacement remains unchanged; per-relay versions stay deferred.

The proposal below is retained in full for a later revisit. Its recommendation for a read
restricted to several relays never received the user's approval.

## Proposed behavior

An ordinary read has one current version per coordinate: the globally newest known event.
A read restricted to relay A has A's current version. A read restricted to A and B has the union
of A's and B's current versions, deduplicated by event ID. This is the recommended meaning of a
multi-relay exclusive read; the user's single-relay answer does not itself settle it.

For the same author, kind and d, t1 on A and newer t2 on B:

```rust
fava.subscribe(filter.clone()).start();                          // t2
fava.subscribe(filter.clone()).only_on_relays([a.clone()]).start(); // t1
fava.subscribe(filter).only_on_relays([a, b]).start();             // t1 and t2
```

If both relays currently have t2, the last read returns t2 once. `on_relays` keeps its current
meaning: it adds network destinations and does not restrict source admission, so it keeps the
ordinary globally current result. No new consumer-facing API is required.

The current version is chosen before applying ordinary predicates. If A replaces t1 with t2
and only t1 matched the requested tags, the A-only result becomes empty. It does not resurrect
t1 because t2 misses the filter. Exact-ID reads retain their existing replacement exception.

## Proposed ownership

- **fava-events** resolves the global current ID and the current ID on each affected relay.
  Ranking stays here, once. A source association can change this decision even when the event
  was globally superseded already.
- **fava-event-store** remains the one retained event store and holds the compact current-ID
  facts supplied by fava-events, globally and per relay. Backfill selects the current IDs of
  the admitted relays before applying ordinary predicates and the existing limits. Historical
  event-source associations do not substitute for current-on-relay facts: a B-current version
  historically seen on A is not A-current after A has advanced. Adapters store the
  supplied facts; they do not interpret NIP-29 or invent a separate version rule.
- **fava-observations** applies resolved event-ID changes for its fixed admitted relay set.
  The resolved change includes whether an event is globally current and all relays on which
  each affected event remains current. An A/B observation retains an old ID while it is still
  current on A, even if B advanced. It compares no timestamps, retains no provenance map, and
  owns no replacement or event history. Existing held-ID membership and indexes remain useful.
- **fava-simple-groups** opens ordinary A-only and B-only queries and keeps each relay URL beside
  its typed query. It adds NIP-29 kinds and tag layouts; it does not work around version selection.

The resolved change needs complete remaining-current relay facts for every affected old ID,
not merely the relay that delivered the new event. These facts are transient input to selection;
the cache remains their retained owner.

## Proposed lifecycle and source facts

A newer local publication is globally known but has no relay source until that relay accepts
or returns it. It therefore changes ordinary reads while leaving A's accepted current version
visible in A-only reads. Acceptance, a new relay association and repeated EVENT delivery use the
same owner path to update per-relay current facts.

For example, t2 from B may already be globally newest when older t1 first arrives from A.
t1 is globally superseded and still becomes A's current version; an A-only observation receives
t1 while the unrestricted observation stays on t2.

Author-qualified deletion markers and coordinate cutoffs keep their existing global meaning.
Deleting a coordinate removes every affected current ID at or before the cutoff, including
IDs that are current only on a relay. Exact-ID reads still honor deletion. A later arrival that
the retained cutoff deletes cannot become a relay's current version.

Expiry removes an event's visibility from global and relay-current selections and observations,
while retaining its rank facts. It does not expose an older historical version, and an older
later arrival cannot become current just because the winner expired, consistent with existing
replacement/expiry behavior.
Stopping an unaccepted publication restores the prior global head under existing rules; no
relay-current head moved for that publication, so it fabricates no relay restoration. Stopping
a publication that had already become relay-accepted is outside that unaccepted-publication path.

Cache eviction retains the current-ID/deletion facts according to existing metadata retention;
it may make a result incomplete, as the cache already allows, but cannot promote a superseded
version merely because the current event was evicted. Held observations continue receiving
resolved removals by ID.

## Cost and boundary

This changes generic replacement metadata, cache/backfill selection, live resolved-change delivery
and the storage adapters. It adds per-relay current-ID facts, not a second event store or a second
NIP-29 state machine. Unscoped behavior and ordinary query/publish syntax stay the same.

The alternative is one newest version across all admitted relays. It preserves the single-A
example but collapses A/B divergence and needs selection relative to each admitted relay set.
The per-relay union better expresses “Preserve each relay’s version” and lets observations apply
already-resolved source facts without redoing rank selection.

Before a future implementation, the user needs to agree that a read restricted to both A and B
returns both different current versions. Exact internal fields and adapter representation are
routine implementation choices after that contract is agreed.
