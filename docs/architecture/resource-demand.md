# Resource demand and ownership

Consumers declare and retain the operations they need. The owner of each
resource combines those demands and decides how to satisfy them. A subscription
requests that a REQ execute on a relay; it does not decide to open or close a
socket. A publication requests delivery of an event; it does not own a connection.

This document defines the intended resource ownership model. It extends the
[owner composition rules](README.md) across query execution, routed operations,
and connections. It is not a claim that resource sharing and filter fragmentation
are already implemented. The responsibility names below do not prescribe new
crates, public types, literal reference counters, or a particular scheduler.

## Ownership follows the resource

| Responsibility | Home | Owns |
| --- | --- | --- |
| Query description | `fava-queries` | What results are requested; no execution or resource lifetime. |
| Routing policy | `fava-routing` and router implementations | Pure calculation of relay choices and the filter fragments assigned to them, with attribution. |
| Query execution | `fava-subscriptions` | Active logical queries, routing-support queries, accepted route results, and their retained relay-read demand. |
| Publication lifecycle | `fava-publications` | Durable intentions, event identity, delivery obligations, and decisions to finish or abandon those obligations. |
| Relay operation management | Within `fava-relays` | Compatible REQ sharing, send execution, wire identities and outcomes, and the connection demand required by those operations. |
| Connection management | Within `fava-relays` | Shared connections, connection attempts, authentication state, and connection acquisition/release policy. |
| Transport | `fava-transport-websocket` or another adapter | Performing the requested physical I/O and returning its results. |
| Assembly | `fava` | Wiring the owners' public operations and observations; no second resource policy. |

These are responsibilities before they are module boundaries. Relay operations
and connections can be internal parts of the same owner. They must nevertheless
have distinct lifetimes: ending a REQ does not necessarily end its connection.

```mermaid
flowchart TD
    Q[Active queries] --> R[Routing and filter fragments]
    R --> O[Relay operation demand]
    P[Publication delivery obligations] --> O
    O --> W[Shared REQs and pending sends]
    W --> C[Connection demand]
    C --> S[Shared connections]
    S --> T[Transport I/O]
```

The arrows represent demand relationships, not an imperative call stack.
Each resource owner exposes its own current state and change signal. Consumers
observe that state to decide their next local transition.

## What a demand means

A demand is a retained claim that a particular operation or resource is needed.
It identifies what is required and which consumer retains that requirement.
Accepting a demand does not mean the resource is already available or that the
operation has succeeded.

The resource owner maintains the aggregate of those claims. Adding a compatible
claim may require no new physical work because an existing operation already
satisfies it. Removing one claim must not disrupt work retained by another.

The aggregate demand is distinct from actual resource state. For example, a
connection may be needed but disconnected, and a send may be pending on a usable
connection. The owner reconciles those facts and performs the necessary effects:

- Needed connection plus no usable connection: acquire one according to connection policy.
- Pending send plus a usable connection: write the required event according to its operation state.
- Active REQ demand plus no matching wire subscription: open that REQ.
- No remaining REQ demand: end that wire subscription and release its connection claim.
- No remaining operation claims on a connection: release it according to the pool's lifecycle policy.

Connection readiness alone never means "send everything again." A completed
operation is no longer pending just because another readiness notification
arrives. Reconnect and uncertain-send handling follow the operation's policy;
the connection pool does not invent a new publication or choose to retry one.

Demand is retained state, not a sequence of increment/decrement messages whose
history must be reconstructed. Handles, registrations, or other mechanisms may
represent claims. The observable requirement is independent consumer lifetime,
including reliable removal when a consumer releases its claim.

## Example: one query, two routed fragments

An app submits this logical query:

```text
kinds: [0], authors: [alice, bob]
```

Routing determines these assignments:

| Relay | Required filter fragment |
| --- | --- |
| relay1 | `kinds: [0], authors: [alice]` |
| relay2 | `kinds: [0], authors: [bob]` |

`Query<Event>` describes the request. `Subscriptions` retains its execution and
the ordinary supporting queries needed by the routers. Routers calculate from
those query results; they do not open REQs themselves. As usable routing results
arrive, Subscriptions admits the corresponding relay/filter demands. It does not
wait for every router to finish before expressing already-selected useful work.

The relay-level operation owner receives two requirements: execute the Alice
fragment on relay1 and the Bob fragment on relay2. Each requirement carries its
relationship to the consuming query. The relay/filter association survives
composition; reducing the route to `{relay1, relay2}` would lose the meaning and
could send the complete Alice-and-Bob filter to both relays.

If another query needs the same compatible Alice fragment on relay1, the relay
operation owner attaches another claim to the existing REQ. Sharing is a property
of the required relay operation, not merely equality of the originating query's
identity. The two consumers keep independent observations and lifetimes.

When the first query closes, its Alice and Bob claims are removed. The Alice REQ
remains because the second query still needs it. The Bob REQ closes if nobody
else needs it. Each closed REQ releases its connection claim; either connection
can still be needed by other REQs or sends.

An EOSE ends the initial response, not necessarily the live query's demand.
Incoming events go through `Events` acceptance. Subscriptions observes Events
and derives results; neither a REQ nor the connection pool owns accepted event
truth. Sharing acquisition must preserve each query's source and occurrence
requirements.

Route changes replace the demands that the query no longer needs. Relevant
captured inputs must be checked when a calculated demand is admitted. A discarded
calculation must not leak a resource claim. Already-admitted work has its own
recorded lifetime; a later input change causes a subsequent local transition,
without requiring the whole graph to become idle at once.

## Example: a publication to relay A

An app requests delivery of a signed event to A. With a durable
`PublicationStore`, Publications records the intention and exact destination.
Events owns local event acceptance. Only after the required acceptance and
publication transitions commit does Publications expose demand to send that
exact event to A.

The assembly attachment retains the corresponding relay operation through the
public relay API. It supplies the required event and relay, not instructions to
connect, authenticate a particular socket, or disconnect later. Relays does not
inspect the Publications owner or receive a callback that scans its internals.

The relay operation retains a compatible connection requirement. The pool may
satisfy it with an existing connection shared by other operations. When the
connection becomes usable, the pending send advances. Relays owns the protocol
exchange and exposes its exact outcome; Publications observes that outcome
through the attachment and records its own delivery transition.

When the send finishes or its demand is withdrawn, its active connection claim
is released. A retained outcome can remain available until Publications records
it without keeping socket work alive. Other operation claims independently
determine whether the connection is still needed.

Closing the app's progress view does not cancel the durable intention. A future
explicit cancellation or abandonment operation belongs to Publications: it must
settle that publication's lifecycle and withdraw the associated operation demand.
The pool must not infer abandonment from a dropped UI handle or a transport
failure. This document does not define a cancellation API or its persistence
format. Withdrawal prevents further work on behalf of the removed claim; it
cannot undo bytes already transmitted or fabricate a remote refusal.

## State, signals, and effects

An owner serializes its local transitions. Each admitted demand change becomes
part of its authoritative state before effects depend on it. For persistent
intentions, this includes the required durable commit. A normal in-memory resource
registration does not require inventing a persistent store.

Committing state and notifying observers are separate obligations. Concurrent
commits must not publish older state over newer state. Wake delivery, observer
callbacks, user-defined destructors, and calls into other owners must run outside
the owner's transition lock. The state-installation and notification mechanism
must preserve both rules; moving an entire update after unlocking is not sufficient.

A signal means "reread current state." It carries no imperative instruction to
mutate a dependent. Demand changes, connection readiness, authentication results,
and operation outcomes wake their dependents. Those dependents reread the relevant
levels and decide their own transitions. Coalesced or repeated wakes must not lose
needed work or duplicate completed work. No polling loop or global event bus is
required.

An effect result returns as input to the owner responsible for that effect. The
owner checks the operation and connection attempt it belongs to and whether it
still applies. A late completion from withdrawn work or an old connection must
not revive a released claim, satisfy an unrelated operation, or authenticate a
replacement connection.

## Sharing and lifetime constraints

- Share only compatible operations and connections. Relay URL or textual filter
  equality alone does not settle authentication, source semantics, or response
  requirements. Incompatible claims must not change each other's behavior.
- Preserve each consumer's initial-response and live-observation contract when
  attaching to existing work. Seeing an old EOSE does not by itself prove that a
  newly attached consumer's acquisition requirement has been satisfied.
- Keep connection reuse separate from REQ reuse. Different REQs can share a
  compatible connection without being merged into one subscription.
- Retaining a readable result need not retain active execution. A live handle
  may explicitly retain a claim; an immutable snapshot does not do so merely
  because it describes former work.
- Releasing one claim has no effect on other claimants. Releasing the final
  claim ends the resource requirement; connection teardown timing remains pool
  policy and must not manufacture another consumer's demand.
- Owner shutdown ends admission and withdraws owned execution demands. Its
  completion contract must distinguish a cancellation request from actual task
  termination and resource release. Retained final observations must not
  silently keep the closed execution graph alive.

Exact compatibility keys, broader filter merging, fragment/fallback composition,
and publication cancellation policy require their own concrete contracts. This
model does not settle them by assuming literal reference counting, one socket per
URL regardless of identity, or unrestricted merging of overlapping filters.

## Relationship to the implementation

The [resource ownership issue inventory](issues/README.md) records the current
gaps, source evidence, and observable criteria for resolving them. It separates
reproduced defects from structural gaps and unresolved admission concerns.

The working tree inspected on 2026-09-09 has retained operation handles and query
execution sharing, but does not yet implement this complete resource model:

| Current mechanism | Required architectural distinction |
| --- | --- |
| `Relays::read` and `Relays::send` start independent tasks that each connect through the transport. | Shared connection ownership must aggregate demand across compatible operations. |
| `Subscriptions` shares query nodes by `QueryId`; relay-read demand IDs incorporate the originating query. | Equivalent compatible relay REQs from independent queries must be shareable below query execution. |
| `DestinationProposal` carries a relay and reason; `Node::read_demand` expands the request's filters over selected destinations. | Routing composition must retain the association between each relay and its assigned filter fragments. |
| `PublicationsSnapshot::send_demand` exposes accepted events with waiting deliveries; the Fava attachment observes it. | Preserve this committed-demand boundary while separating operation retention, result retention, and pooled connection lifetime. |

The per-operation connection model documented in [Relays](relays.md) describes
the implemented stage. This document specifies the resource model it must evolve
toward. Existing [routing](routing.md), [subscription](subscriptions.md),
[authentication](authentication.md), and [publication](publications.md) behavior
must remain explicit during that change; passing isolated operation tests does
not establish shared-resource correctness.

## Observable acceptance criteria

The implementation must demonstrate these relationships through public operations:

1. Two independent compatible consumers share the same relay REQ. Removing one
   leaves the other working; removing the last ends that REQ.
2. Multiple compatible REQs and sends share a connection. Completing one send or
   closing one REQ leaves the others working; removing all demand permits release.
3. The Alice/Bob query creates the correct filter at each selected relay. A route
   change replaces only the obsolete claims, with attribution preserved.
4. Repeated readiness or change notifications do not duplicate a completed send
   or create another claim for an already-retained operation.
5. Incompatible authentication or response requirements do not share an operation
   in a way that changes either consumer's observable behavior.
6. Late results after withdrawal, route replacement, reconnect, or shutdown cannot
   resurrect obsolete work. Completed outcomes remain attributable and readable
   according to their owner contracts.
7. Reentrant observation does not block an owner transition, concurrent admission
   cannot overwrite a newer level, and shutdown completion proves the documented
   resource release even while final snapshots remain held.
