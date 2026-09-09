# Fava architecture

[Resource demand and ownership](resource-demand.md) defines how retained query
and publication demand drives shared relay operations and connection lifetimes.

Fava is assembled from independently complete state machines. Each owns one mutable truth, exposes its current state and a change signal, and depends only on the public state of other owners.
These long-lived owners form a graph of public level-state handles. Ephemeral effects are async calls, not owners or graph nodes.
The `fava` crate is assembly, not ownership. It creates the chosen parts, wires their public signals together, keeps them alive and presents one convenient app entry point. It contains no domain state machine and makes no cross-domain decision.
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
| Accounts | Known accounts, the current account, signer attachment and the session payload | [accounts](accounts.md) |
| Events | Verified events, relay occurrences, replaceable winners, deletions and expiry | [events](events.md) |
| Publications | Durable app intentions, one produced or supplied event id, pending-projection eligibility and event-qualified delivery outcomes | [publications](publications.md) |
| Routing | Active Routes, pure Router contributions, supporting Subscription interests and combined relay choices | [routing](routing.md) |
| Relays | Relay aggregates, NIP-11 documents, compatible physical Connections, authentication and Connection-qualified wire work | [relays](relays.md) |
| Subscriptions | Open app queries, routing-support queries and their current derived results | [subscriptions](subscriptions.md) |
[Authentication](authentication.md) defines the NIP-42 state owned by Relays, the one app policy that decides each challenge, and how exact reads and sends wait without learning that protocol.
Storage belongs behind its owner boundary. Events requires one app-supplied `EventStore`; Publications requires one `PublicationStore`. The MVP supplies memory for Events and redb for Publications. The cross-cutting rules are described in [persistence](persistence.md).
[Queries](queries.md) describes the closed reactive plan, complete correlated values, typed selection-family projection and contribution semantics evaluated by Subscriptions.
[NIP-29 simple groups](nip29.md) applies these primitives to relay-hosted groups without adding protocol-owned state.
[Local-first operation](local-first.md) describes how accepted local work becomes visible immediately and later progresses through these owners without a central pipeline.
The [Mosaico MVP](mosaico-mvp.md) defines the first deliberately constrained product profile and its executable proof. Its [implementation plan](mvp-plan.md) delivers that profile in six gated slices and ends at the actual Mosaico binary.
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
A publication reads account state through the same account view available elsewhere. Once Events has accepted its signed event and Publications has a committed destination, Publications exposes semantic send demand. Relays alone turns that demand into wire work.
A subscription reads events and publications to derive its current answer. A pending publication is not copied into event state merely to make the subscription see it. One final Query contains a closed plan of nested reactive values; the app never opens or coordinates those intermediate reads. Every materialized event selection carries one `ReadRelays` value—routed, exact acquisition, or exact acquisition plus occurrence qualification—so no hidden flag or outer override can change its relay behavior. Each routed `SubscriptionSource` exposes the exact Route already retained for that selection; no second root call creates one merely for inspection. Subscriptions owns plan-node values, current contributor membership, materialized selection families and their bound matches.
A Router declares ordinary raw Queries. Routing opens them through the same synchronous `Subscriptions::subscribe` operation used by apps and retains the handles while its Route needs them. Subscriptions owns those query nodes, matches, per-relay source state and exact contributor identities; Routing owns only the Route projection computed from their revisioned current states. Every supporting selection is explicit, so this reuse cannot recurse through Routing.


## Local consistency
Every invariant must fit inside one owner.
Accepting a publication, assigning its stable identity and making it durable are one Publications transition. Accepting an event, recording its occurrence and choosing a replaceable winner are one Events transition.
Cross-owner atomicity is avoided through derivation. Once a publication is accepted, a subscription reads it directly when building its pending projection. Signing records a candidate in Publications but does not make it an accepted Event. Events commits acceptance independently. During the valid overlap before Publications retires its projection, Subscriptions correlates both current facts, exposes the Events-owned match and suppresses the pending one. It does not wait for a second owner to copy truth or require both owners to commit together.
If correctness requires 2 owners to commit together, the ownership boundary is wrong and the state moves to the owner that can preserve the invariant locally.


## Derived state
Other owners may derive values from current state, but derived values never become competing truth.
```text
Accounts.current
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
- Subscriptions exposes semantic read demand;
- Routing retains ordinary supporting Subscriptions and turns their complete current states into target-attributed relay choices;
- Relays loads NIP-11 documents required by current demand, creates physical Connections retained by semantic demand, authenticates them through one app policy, and translates demand into Connection-qualified Nostr wire work.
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
Routing owns live route projections but no connection, event, publication or subscription state. Each router is independently optional; `fava` only assembles the chosen set.
Routing and Subscriptions directly use each other's public primitives: Subscriptions requests Routes for implicit selections, while Routing opens explicit supporting Subscriptions. Explicit acquisition makes the recursion finite. This mutual use may make the provisional two-crate split wrong; it does not justify a second query type, privileged callback or bridge state. The implementations may be colocated while their mutable truths remain separately owned.
Protocol packages are named for concepts such as follows, articles, bookmarks and simple groups. They construct `Query<T>`, reactive `ValueSet<T>`, typed selection families, bound-match projections, complete builders and tolerant decoders from public owner values. A bound-match projection receives the complete binding value beside each matching `EventMatch`; it never receives an internal node id or wire filter. Protocol packages never subscribe, publish, connect, persist state, sign or register runtime behaviour.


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
