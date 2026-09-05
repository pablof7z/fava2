# Subscriptions
A subscription maintains the current answer to one declarative description of wanted events.


## Owned state
- the immutable final [query](queries.md) supplied by the app;
- its dependency graph over Accounts, Events, Publications, Routing, relay documents and relay source state;
- shared current values and contributor membership for equivalent query nodes;
- materialized selection families and their bound matches;
- each Subscription's current derived result;
- its current semantic read demand;
- its source revisions, revision and change signal.
Events remains the owner of accepted events and Publications remains the owner of pending intentions. Subscription results and indexes are derived and rebuildable.


## Opening
Opening a subscription is synchronous, finite and performs no network I/O. Subscriptions attaches to each owner's change signal before reading that owner's current revision, evaluates one coherent initial projection from those level snapshots, commits one Subscription revision and returns the handle. The same operation opens app subscriptions and the explicit raw subscriptions retained by Routing; there is no internal read door.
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
[Queries](queries.md) defines the closed structural plan, reactive `ValueSet<T>` inputs, correlated values, typed selection families and protocol projections. The app opens one final query. Each materialized event selection carries one `ReadRelays` value—`Routed`, `From(exact relays)` or `OnlyFrom(the same exact relays)`—and Subscriptions owns what that value causes. Protocol packages own no subscription lifecycle.
An arbitrary callback cannot determine remote acquisition because Fava could not inspect or translate it. A protocol package may attach a pure final-result projection after the generic expression has already determined current matches and semantic read demand. A projection over a selection family instantiated from `ValueSet<V>` receives one `BoundMatch<V>` for every binding value and matching event; it does not recover bound matches from deduplicated raw matches, source entries or filters.
The closed plan may require a bound event's author to equal the usable NIP-11 `self` key of a relay field in that same value. Subscriptions then retains relay-document demand, observes the Relay's current level and qualifies bound matches before projection. This is an inspectable generic predicate, not a protocol callback or private Relays read.
Routing opens each Router-declared raw Query through this ordinary subscribe operation and retains the returned handle for the Route's lifetime. Every acquisition-bearing selection in that Query is explicit, so opening it creates no nested Route. The Router receives complete `SubscriptionState<EventMatch>` values keyed by normalized Query identity; it never receives a handle, notification payload or private read path.
Equivalent app and Routing Queries share the same normalized node and semantic demand. Subscriptions records exact `(Route, Router, Query)` contributor identities and derives retention from that set rather than incrementing an unauditable count. One contributor leaving cannot remove work another still needs. When Routing replaces a routed selection's `RoutedRead`, new contributors attach before obsolete ones leave, so shared read state cannot disappear between Route revisions. Publication route work has no replacement operation.


## Propagation
When a dependency changes, Subscriptions marks only dependent query nodes dirty, reevaluates them in dependency order and commits every affected Subscription result and semantic read demand before signalling those handles.
```text
new current kind 3
→ followed pubkeys change
→ dependent kind 992 selection changes
→ cached kind 992 result and semantic read demand change
→ one settled Subscription revision becomes current
new NIP-11 relay key
→ relay-author-qualified bound matches change
→ old-author typed contributions retract and new-author contributions enter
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
Subscriptions keeps a derived reverse index from event id, author, kind and exact single-letter tag pair to normalized filter branches, plus an unindexed set for branches with no such axis. Filters inside one `EventSelection` are alternatives, so each branch chooses its own anchor and registers independently. For one changed event, Subscriptions gathers branches reachable through that event's characteristics, includes unindexed branches, deduplicates their selection nodes, then applies every complete filter and the selection's `ReadRelays` predicate.
The candidate index and normalized query graph change together in one Subscriptions transition. The index is rebuildable from that graph after recovery and owns no event fact. Its correctness invariant is that every current filter branch is present under one covering anchor or in the unindexed set; complete predicate evaluation then rejects false-positive candidates. The candidate set may still contain every active branch when filters share a broad anchor or lack an indexed axis. The index improves selective cases without promising a better worst case than scanning the normalized graph.
Subscriptions also keeps reverse result membership from an event id to its current selection and bound-value contributions. A replacement, deletion or expiry can therefore retract the old result without scanning every query. An Events change names every affected id and coordinate; a relay occurrence change rechecks the existing event because an `OnlyFrom` selection may begin matching without a new body. If Events returns `SnapshotRequired` because retained change descriptions no longer cover Subscriptions' revision, Subscriptions rebuilds results from one coherent Events snapshot. Ordinary revision advancement remains incremental.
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
Subscriptions derives the overlap rule from both owners' current levels. When one or more current `PublicationId` values and their materialized event ids identify an Events-owned accepted event, it exposes one `EventMatch::Event` with the complete derived set of matching publication identities and suppresses every matching `EventMatch::Publication`. Publishing the same signed bytes again can therefore add another correlation without duplicating the accepted event match. Events does not store publication lifecycle. Publications may retain their signed materializations for delivery, but only Events owns whether that event is accepted and current.
Before signing, the pending match has the stable publication id and no event id. After signing but before Events acceptance, the pending match remains visible with its candidate event id and is not presented as verified. After Events acceptance, the Event match is visible even if Publications has not yet retired its projection. A local Events acceptance has no relay occurrence, so `only_from` still excludes it until Events records an occurrence at the required relay.
If Events refuses the candidate or cannot commit it, no Event match appears and the pending projection remains eligible with the materialization ending inspectable through its Publication. If the process crashes after Events commits but before Publications retires it, recovery rereads both owner levels, exposes the Event once and may replay Events acceptance idempotently before completing the Publications transition. A recorded refusal or failure is not replayed. No repair poll is required. Once retired after committed acceptance, the pending projection cannot reappear because the accepted event is later replaced, deleted or expired.


## Knowledge
A result carries one `SubscriptionSource` for every current materialized event selection. A `Routed` source exposes the exact Route handle Subscriptions already retains; explicit sources expose no Route. The selection's `ReadRelays` value says whether its relays come from that live Route or are exact and fixed; the source entry separately reports current relay-set progress and each relay's `SubscriptionRelayState::{Pending, Live, Stopped}`. `Pending` covers connection waiting, request assembly and authentication waiting as well as a live `REQ` before `EOSE`; those finer wire phases remain on `RelayRead`. `Live` means the relay sent `EOSE`: its stored-event phase ended, but the request remains open for later events. `Stopped` retains Relays' exact `RelayReadEnd`, such as the relay's `CLOSED` words or exact app-declined, relay-refused, or locally failed authentication end. It is a derived source projection of the Relays-owned ending, not a second stop fact or failure vocabulary.
When the selection requires relay-author qualification, the same source also reports whether that relay's current author is unknown or names a usable public key. There is no second root operation that creates another Route for inspection. Subscriptions does not rename a stopped source as empty data or a global query failure. Correlated selections such as one NIP-29 `(group id, relay)` therefore remain independently attributable without exposing wire filters or internal query-node ids. `SubscriptionSource` is an availability view, not projection correlation input; neither apps nor protocol packages parse it to recover which value produced a match.
`Routed` with no current choices, `From([])`, `OnlyFrom([])` and no materialized selection are four different levels. The first retains a live Route and may still show local matches; the second is fixed local-only and may show local matches; the third can match nothing; the fourth has no source entry. A currently `Settled` relay set does not erase those distinctions. Selection-result normalization and contributor sharing include the `ReadRelays` mode and exact set. Acquisition demand is derived separately, so `From(R)` and `OnlyFrom(R)` over equal filters may share one relay request without sharing matcher state or results.
No matches while the relay set is unsettled differs from no matches after every current relay became `Live`. Neither is a claim that no matching event exists globally.
Relays owns receipt of `EOSE` or a stopped result for an exact wire request. Subscriptions maps that current fact onto every semantic selection actually covered by the immutable request. A later query can inherit `Live` only when the same request covered its normalized demand and its initial result came from the accepted Events state populated by that request. Socket loss returns only unfinished demand to `Pending`; the replacement request has a new identity, so `EOSE`, `CLOSED` or authentication results naming the ended Connection cannot settle it. A source already stopped by `CLOSED` or an `AuthenticationEnd` remains stopped for that semantic demand and is not retried merely because a Connection changes. Subscriptions never turns one or several completed sources into global completeness.
An outbox supporting Subscription therefore exposes two orthogonal current values to Routing:
- accepted kind `10002` results, whose existence and winner come from Events;
- `Pending`, `Live` or `Stopped` state for each exact indexer relay and covered author set, derived from Relays.
No result synthesizes an empty kind `10002`. A real accepted list with no applicable relay can be known-empty; no accepted list after every relay in a non-empty exact source set becomes `Live` is only absent from those relays' stored-event phases. With no accepted list and no configured source, the Route target remains unresolved because no source established absence. The supporting Subscription stays live, so a later event can change the accepted-list value without rewriting earlier source state.


## Does not own
- accepted events;
- the current account;
- relay documents, connections or `REQ` ids;
- Route projections or Router contributions;
- publication state;
- app presentation.
