# Fava architecture

[Resource demand and ownership](resource-demand.md) defines how retained query
and publication demand drives shared relay operations and connection lifetimes.
[The implementation milestone plan](resource-demand-plan.md) tracks the concrete
ownership migration, deletion targets and public proof. The demand migration is
committed and passes full stable workspace/fixture gates. A separate inherited
[publication uncertainty decision](issues/publication-uncertainty-authority.md)
remains open; those passes are not a claim that every foundation concern is solved.

Fava is assembled from independently complete state machines. Each owns one mutable truth, exposes its current state and a change signal, and depends only on the public state of other owners. Memory-backed owners and retained relay operations expose shared immutable levels through `fava-live`: `snapshot()` reads current state, `live()` attaches an independent cursor, and `Closed` reports producer shutdown without discarding the final level.
These long-lived owners form a graph of public level-state handles. Ephemeral effects are async calls, not owners or graph nodes.
The `fava` crate is assembly, not ownership. It creates the chosen parts, wires their public operations and signals together, keeps them alive and presents one convenient app entry point. It contains no domain state machine and makes no cross-domain decision. Subscriptions retains concrete relay reads/documents for its own selected work. The delivery attachment opens sends only for already-committed Publications demand and retains each terminal result until delivery recording commits. Dropping the assembled graph stops these attachments and relay work.
Code in these documents is illustrative. It demonstrates what an app must be able to express; names and exact types remain open until explicitly settled.
`SPEC.md` supplies requirements and examples, but it does not silently settle architecture. Any deliberate disagreement is named in the relevant concept document.


## Local transition loop
Every state owner follows the same loop:
```text
input
  │
  ▼
local state transition
  │
  ▼
new current state ── change signal
  │                         │
  ▼                         ▼
required effects       dependants reread
  │                     public current state
  ▼
outside result
  │
  └── returns as another input
```
A signal only wakes a dependant. The dependant rereads current state and performs its own local transition. It never reconstructs another owner's state from notifications.
Network and signing work remain concurrent. Each owner serializes only its own transitions.


## Ownership
| Owner | Mutable truth | Document |
|---|---|---|
| Accounts | Live known accounts, current selection, signer attachment and signer availability | [accounts](accounts.md) |
| Events | Verified events, relay occurrences, replaceable winners, deletions and expiry | [events](events.md) |
| Publications | Durable app intentions, one produced or supplied event id, pending-projection eligibility and event-qualified delivery outcomes | [publications](publications.md) |
| Routing | Pure request, Router contribution, attribution, selection, Route-state and read-only Route vocabulary | [routing](routing.md) |
| Relays | Retained read/send/document operations, protocol attempts, authentication and autonomous transport work | [relays](relays.md) |
| Subscriptions | Open app queries, retained route execution, routing-support handles, revisions and current derived results | [subscriptions](subscriptions.md) |
[Authentication](authentication.md) defines the NIP-42 state owned by Relays, the one app policy that decides each challenge, and how exact reads and sends wait without learning that protocol.
Storage belongs behind its owner boundary. Events requires one app-supplied `EventStore`; Publications requires one `PublicationStore`. The MVP supplies memory for Events and redb for Publications. The cross-cutting rules are described in [persistence](persistence.md).
[Queries](queries.md) describes the closed reactive plan, complete correlated values, typed selection-family projection and contribution semantics evaluated by Subscriptions.
[NIP-29 simple groups](nip29.md) applies these primitives to relay-hosted groups without adding protocol-owned state.
[Local-first operation](local-first.md) describes how accepted local work becomes visible immediately and later progresses through these owners without a central pipeline.
Fava2 has no external consumers. This repository therefore contains no consumer integration, migration, legacy adapter or compatibility path; any future consumer starts from the then-current API only after an explicit decision.
The [provisional API](API.md) exercises these boundaries as public Rust shapes. It is a plausibility sketch rather than a settled or exhaustive symbol inventory.
These are ownership boundaries before they are crate boundaries. A crate is justified when the owner is independently coherent, the app imports it separately, another implementation exists, or platform dependencies must be isolated.


## Composition
Owners compose through narrow, typed relationships:
- a read-only current-state view;
- a change signal;
- operations that request a transition;
- effect results returned as inputs.
There is no global event bus, shared mutable state or private inspection of another owner.
An internal component uses the same public operation and complete current state an app could use when the semantics are the same; it gets no alternate internal door. Retaining a related public handle does not transfer ownership. Only long-lived mutable state earns a handle: a transient signature call is an effect owned by the caller's state machine, not another state owner.
A publication reads account state through the same account view available elsewhere. Once Events has accepted its signed event and Publications has a committed destination, Publications exposes semantic send demand. Fava's delivery attachment turns that already-committed item into one retained relay send and holds its factual outcome until Publications records it.
A subscription reads owner levels to derive its current answer. A pending publication is not copied into event state merely to make the subscription see it. One final `Query<T>` contains nested fixed, live, event, document, and typed-transform branches; the app never opens or coordinates intermediate reads. Every event leaf captures one `EventSource`—routed, exact acquisition, or exact acquisition plus occurrence qualification—so no outer override changes its relay behavior. Each routed `SubscriptionSource` exposes the exact Route already retained for that leaf; no second root call creates one merely for inspection.
A Router declares ordinary typed Queries and calculates only from the ordered `QueryResult<T>` values supplied to it. Subscriptions validates those declarations, opens them through the same synchronous `subscribe` operation used by apps, retains their handles, and publishes complete `RouteState` revisions. `fava-routing` defines the pure projection and composition vocabulary but owns no executor. Every supporting event selection is explicit or local-only, so this reuse cannot recurse through routing.


## Local consistency
Every invariant must fit inside one owner.
Accepting a publication, assigning its stable identity and making it durable are one Publications transition. Accepting an event, recording its occurrence and choosing a replaceable winner are one Events transition.
Cross-owner atomicity is avoided through derivation. Once a publication is accepted, a subscription reads it directly when building its pending projection. Signing records a candidate in Publications but does not make it an accepted Event. Events commits acceptance independently. During the valid overlap before Publications retires its projection, Subscriptions correlates both current facts, exposes the Events-owned match and suppresses the pending one. It does not wait for a second owner to copy truth or require both owners to commit together.
If correctness requires 2 owners to commit together, the ownership boundary is wrong and the state moves to the owner that can preserve the invariant locally.


## Derived state
Other owners may derive values from current state, but derived values never become competing truth.
```text
Accounts.snapshot
      │
      ▼
current account's follow-list query
      │
Events.current winners
      │
      ▼
followed pubkeys
      │
      ▼
kind 992 subscription and semantic read demand
```
When Accounts or Events changes, Subscriptions wakes, rereads both and updates the current query graph. Neither Accounts nor Events knows that follows or kind `992` exist.
A relay event is accepted into Events before Subscriptions matches it. The `REQ` that discovered the event does not own it: every current Subscription whose query and source constraint match can receive it.
A cached projection records the source revisions from which it was built. `current()` returns the latest complete Subscription revision already committed; a source change schedules the next local transition and never makes that read wait for global quiescence.


## Effects
Each owner performs only effects intrinsic to its responsibility:
- Accounts attaches signers, tracks their availability and performs every signing request through one operation;
- Events stores accepted event state;
- Publications asks Accounts to sign, acquires routed destinations and exposes semantic send demand only after Events acceptance;
- Subscriptions turns its semantic read demand into retained concrete relay operations;
- Subscriptions retains ordinary supporting queries and uses pure routing calculation to publish attributed relay choices;
- Relays autonomously loads retained NIP-11 documents, connects retained reads and sends, authenticates them through one app policy, and reports public operation state.
Effect results return through the public state of the owner that performed them. They do not mutate another owner's state from the outside.
Timers are allowed for deadlines, protocol timeouts and backoff. A timer never exists merely to reread another owner's state.


## Growth rule
A new requirement must fit one form:
1. new mutable truth gets one owner and explicit transitions;
2. a value computed from existing truth becomes a projection;
3. outside work becomes an effect owned by the state machine that needs its result;
4. protocol meaning becomes a pure constructor, decoder, query, projection or complete builder;
5. a new implementation satisfies an existing boundary.
A feature that requires inspecting another owner's internals, maintaining a synchronized copy, or adding a root-level decision reveals a missing primitive or a wrong ownership boundary.


## Provisional crate shape
```text
fava                         assembly and app-facing delegation only
fava-accounts                account and current-account state
fava-live                    shared immutable snapshot and wake observation
fava-events                  accepted event state over one required EventStore
fava-event-store-memory      volatile MVP EventStore
fava-publications            durable intentions over one PublicationStore
fava-publications-redb       durable MVP PublicationStore
fava-routing                 router composition and active route projections
fava-router-app              relays always included in implicit routes
fava-router-outbox           relay-list routing and indexer discovery
fava-router-hints            relay hints and event occurrences
fava-router-fallback         relays used when ordinary routers currently contribute none
fava-relays                  relay aggregates, Connections, authentication and Nostr wire state
fava-subscriptions           queries, projections and subscription demand
fava-transport-websocket     WebSocket translation isolated from relay state
fava-signer-*                independently chosen signer implementations
fava-<protocol-concept>      pure protocol packages
```
The exact crate split remains provisional. The rule is not "one concept document, one crate." The rule is that `fava` may not absorb ownership simply because several parts need assembly.
Subscriptions owns live route projections but no router policy, accepted event truth, publication ledger, or relay connection. Each router is independently optional; `fava` only assembles the ordered set. The dependency is one-way: Subscriptions uses the query and pure-routing vocabularies, while `fava-routing` has no dependency on Subscriptions.
Protocol packages are named for concepts such as follows, articles, bookmarks and simple groups. They construct the same `Query<T>`, typed transformations, complete builders, and tolerant decoders used by applications and routers. Associations retain the complete contributing accepted records or fixed/live/document inputs. Protocol packages never subscribe, publish, connect, persist state, sign, or register runtime behaviour.


## App entry point
An app may still hold one `Fava` value:
```rust
// Illustrative only.
let fava = Fava::new(...);
fava.log_in(signer).await?;
fava.subscribe(query);
fava.publish(change).await?;
```
Each method delegates to its owner. `Fava` adds no alternate path, hidden state or policy. Internal parts compose without going back through a god object.
