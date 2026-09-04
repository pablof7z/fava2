# Subscriptions

A subscription maintains the current answer to one declarative description of wanted events.

## Owned state

- the immutable final [query](queries.md) supplied by the app;
- its dependency graph over Accounts, Events, Publications, Routing and relay source state;
- shared current values and contributor membership for equivalent query nodes;
- materialized selection families and their bound matches;
- each Subscription's current derived result;
- its current semantic read demand;
- its source revisions, revision and change signal.

Events remains the owner of accepted events and Publications remains the owner of pending intentions. Subscription results and indexes are derived and rebuildable.

## Opening

Opening a subscription is synchronous, finite and performs no network I/O. Subscriptions attaches to each owner's change signal before reading that owner's current revision, evaluates one coherent initial projection from those level snapshots, commits one Subscription revision and returns the handle.

It does not wait for every owner to become globally quiet. If an owner advances during opening, its level signal remains changed relative to the captured revision and causes the next Subscription transition after the handle exists. No commit can be missed and no synchronous fixed-point loop is required.

```rust
// Illustrative only.
let subscription = fava.subscribe(
    Query::events().kinds([992]),
);

render(subscription.current().result);
subscription.changed().await;
render(subscription.current().result);
```

Waiting is optional and means only "wake me when the current result changes." The signal is not the result. Reading `current()` returns the latest complete Subscription revision already committed; it never waits for another owner or runs an unbounded catch-up loop.

Accepted Publications contribute pending projections immediately. A matching subscription may therefore show an unsigned local publication before an event id or signature exists. Signing may add a candidate event id without making it an Events-owned match. [Local-first operation](local-first.md) defines the later Events acceptance and overlap-safe replacement.

## Composition

[Queries](queries.md) defines the closed structural plan, reactive `ValueSet<T>` inputs, correlated values, typed selection families and protocol projections. The app opens one final query. Subscriptions owns the resulting dependency graph; protocol packages own no subscription lifecycle.

An arbitrary callback cannot determine remote acquisition because Fava could not inspect or translate it. A protocol package may attach a pure final-result projection after the generic expression has already determined current matches and semantic read demand. A projection over a selection family instantiated from `ValueSet<V>` receives one `BoundMatch<V>` for every binding value and matching event; it does not recover bound matches from deduplicated raw matches, source entries or filters.

Subscriptions also reads supporting descriptions from every active Route and owns the corresponding internal query nodes. Each supporting Query already carries explicit acquisition policy in its event selection, so it creates no route of its own. Its accepted matches and exact replay progress remain current query state that the originating router can read; they are not hidden notifications or a second relay-read path.

## Propagation

When a dependency changes, Subscriptions marks only dependent query nodes dirty, reevaluates them in dependency order and commits every affected Subscription result and semantic read demand before signalling those handles.

```text
new current kind 3
→ followed pubkeys change
→ dependent kind 992 selection changes
→ cached kind 992 result and semantic read demand change
→ one settled Subscription revision becomes current
```

The app receives one change after the dependent projection has settled, not each intermediate step.

Equivalent normalized query nodes share their current values and demand. Dropping one Subscription removes only its interest; shared work remains until no current graph needs it.

For every current value, Subscriptions retains the current owner facts that contribute it. The first contributor adds the value and its dependent work. Equal later contributions do not duplicate either. Removing one contributor leaves the value current; removing the last retracts the value, its materialized selections and results unique to that dependency. Contribution state is derived and rebuildable, never copied back into Events, Publications or Accounts.

## Event matching

A relay `REQ` is not a private channel to the Subscription that caused it. Every relay event first passes through the normal Events acceptance transition. After that commit, Subscriptions considers the changed event for every active query whose selection and source constraint may match it.

```text
Subscription A wants kinds:[1111]
Subscription B wants kinds:[1111], authors:[alice]
→ B creates read demand at alice's outbox relay
→ that relay delivers alice's kind 1111
→ Events verifies and commits it with that relay occurrence
→ A and B both gain the event
```

The wire subscription id attributes `EOSE` and request coverage. It never decides which app Subscription may see an accepted event.

Subscriptions may maintain an internal match index from kind, author, id and tag axes to candidate query nodes. It still applies the complete predicate and source constraint to each candidate. This index and the query graph are derived: Events wins if either disagrees and Subscriptions rebuilds them from current owner state.

A newly accepted id, a changed relay occurrence, a replaceable winner, a deletion and an expiry can all change results. Events therefore exposes revisioned affected ids and coordinates after each commit rather than only announcing newly seen event bodies.

An ordinary routed query, or an explicit acquisition-only query, can use a matching event accepted from any local source. A query with an exclusive relay-source constraint matches only after Events records an occurrence from one of those relays. Implicit routing never creates an exclusive result scope.

For a selection family bound from `V`, matching retains one `BoundMatch<V>` for every binding value and event that satisfied a materialized selection. One event may therefore have two bound matches when it satisfies two distinct values. The generic `SubscriptionState.matches` view remains deduplicated by the underlying match; protocol projection consumes the bound matches and never tries to reconstruct them from that raw view.

## Publication promotion

Promotion is an ordered handoff across two owner-local transitions, not a transaction spanning Publications and Events:

```text
Publications accepts the intention
→ its pending projection may become visible

Publications records a signed materialization
→ the pending projection remains eligible, now with a candidate event id

Events independently verifies and commits the signed event
→ Events state becomes readable and Events signals
→ Subscriptions prefers the Events-owned match during any overlap

Events returns committed acceptance to Publications
→ Publications retires the pending projection in its next transition
```

Subscriptions derives the overlap rule from both owners' current levels. When the stable `PublicationId` and Publications' current materialized event id identify an Events-owned accepted event, it exposes one `EventMatch::Event` with a derived publication correlation and suppresses the matching `EventMatch::Publication`. Events does not store publication lifecycle. Publications may retain its signed materialization for delivery, but only Events owns whether that event is accepted and current.

Before signing, the pending match has the stable publication id and no event id. After signing but before Events acceptance, the pending match remains visible with its candidate event id and is not presented as verified. After Events acceptance, the Event match is visible even if Publications has not yet retired its projection. A local Events acceptance has no relay occurrence, so `only_from` still excludes it until Events records an occurrence at the required relay.

If Events refuses the candidate, no Event match appears and the pending projection remains eligible. If the process crashes after Events commits but before Publications retires it, recovery rereads both owner levels, exposes the Event once and may replay Events acceptance idempotently before completing the Publications transition. No repair poll is required. Once retired after committed acceptance, the pending projection cannot reappear because the accepted event is later replaced, deleted or expired.

## Knowledge

A result carries one `SubscriptionSource` for every current materialized event selection. That source names the semantic selection, whether routing may still add relays, and each current relay's `pending` or `EOSE` replay state. Correlated selections such as one NIP-29 `(group id, relay)` therefore remain independently attributable without exposing wire filters or internal query-node ids. `SubscriptionSource` is an availability view, not projection correlation input; neither apps nor protocol packages parse it to recover which value produced a match.

No matches while the relay set is unsettled differs from no matches after every current relay reached `EOSE`. Neither is a claim that no matching event exists globally.

Relays owns receipt of `EOSE` for an exact wire request. Subscriptions maps that fact onto every semantic selection actually covered by the immutable request. A later query can inherit that progress only when the same request covered its normalized demand and its initial result came from the accepted Events state populated by that request. Subscriptions never turns one or several completed sources into global completeness.

An outbox supporting subscription therefore exposes two orthogonal facts to Routing:

- accepted kind `10002` results, whose existence and winner come from Events;
- `pending` or `EOSE` replay progress for each exact indexer source and covered author set, derived from Relays.

No result synthesizes an empty kind `10002`. A real accepted list with no applicable relay can be known-empty; no accepted list at `EOSE` is only absent from that source's stored replay. The supporting subscription stays live, so a later event can change the accepted-list fact without rewriting the earlier replay-progress fact.

## Does not own

- accepted events;
- the current account;
- relay connections or `REQ` ids;
- route projections or router opinions;
- publication state;
- app presentation.
