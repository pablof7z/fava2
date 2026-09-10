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

This contract incorporates the settled routed-REQ Pad through revision 29,
`fava2/2026-09-routed-req-resource-ownership`. Implementation is now authorized;
[the milestone plan](resource-demand-plan.md) records the changes, removal targets,
proof still required, and remaining implementation decisions separately.

## Ownership follows the resource

| Responsibility | Home | Owns |
| --- | --- | --- |
| Query description | `fava-queries` | What results are requested; no execution or resource lifetime. |
| Routing policy | `fava-routing` and router implementations | Pure calculation of relay choices and the filter fragments assigned to them, with attribution. |
| Query execution | `fava-subscriptions` | Logical result derivation, independent observations, supporting queries, and generation-safe retained relay/filter acquisitions. No wire grouping. |
| Publication lifecycle | `fava-publications` | Durable intentions, event identity, delivery obligations, and decisions to finish or abandon those obligations. |
| Relay operation management | Within `fava-relays` | Per-relay pending filter groups, fixed deadlines, active covering REQs, independent consumer claims, sends, wire identities and outcomes. |
| Relay registry and connection demand | Within `fava-relays` | Compatible relay-instance selection and aggregate generic connection demand; no query or publication policy. |
| Connection management | Each relay instance within `fava-relays` | Physical attempts, authentication, readiness, reconnect, frame dispatch and teardown. No query filters or grouping deadlines. |
| Accepted events | `fava-events` and its store | Accepted event truth and immutable reads shared by query results; no per-query or relay-owned event cache. |
| Transport | `fava-transport-websocket` or another adapter | Performing the requested physical I/O and returning its results. |
| Assembly | `fava` | Wiring the owners' public operations and observations; no second resource policy. |

These are responsibilities before they are crate boundaries. A split into
`fava-relay-pools -> fava-relay` is a candidate packaging of the registry and
single-relay owner, not a second socket authority or a required app-facing pool.
One compatible relay instance owns its connection and REQ components. Ending a
REQ does not necessarily end its connection.
The pool -> relay -> transport diagram describes execution, not Rust dependencies:
the WebSocket adapter implements and depends on the relay-owned `Transport`
contract; assembly supplies that concrete adapter to Relays.

```text
fava-subscriptions                         fava-publications
  selected relay/filter claims               committed send demand
              |                              | via fava attachment
              +------------------------------+
                             |
            fava-relays: operation demand admitted
                 |                          |
       REQ grouping / send state    generic connection claim NOW
                 |                          |
                 |                 registry -> relay connection owner
                 |                       connect / retry / ready
                 |                          |
                 +---- due + ready -> wire work
                                      |
                           fava-transport-websocket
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
- New REQ demand: attach to compatible active coverage, otherwise group pending
  filters; retain connection demand immediately, independently of grouping.
- Due pending group plus a usable connection: send the grouped REQ immediately.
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

An EOSE ends the initial response, not the live query's demand.
Incoming events go through `Events` acceptance. Subscriptions observes Events
and derives results; neither a REQ nor the connection pool owns accepted event
truth. Sharing acquisition must preserve each query's source and occurrence
requirements.

Routes stream in; selection chooses a subset for each portion, not every proposed
relay. Admitted assignments accumulate for the lifetime of the logical request.
A changed router preference does not remove an earlier acquisition. Repeated
proposals do not create duplicate claims. Ending that request, or explicitly
replacing the logical request in a derived query, releases its acquisition set.

Subscriptions validates relevant inputs and request generation before admitting
new claims. A stale calculation must not leak a claim or revive a closed query.
Demand admission and result publication are separate local decisions; neither
requires the whole graph to become idle.

Mechanically, query evaluation produces a desired `EventRequest` level.
Subscriptions admits that level with its request generation in a short local
transition. Its owned reconciler observes the admitted level and acquires or
releases supporting queries, routes and relay/filter claims outside transition
locks. It does not legitimize already-started effects with a final stale check.
Route replacement reservation, commit and close share one local transition;
foreign preparation and retired-value destruction occur outside it. A late
preparation cannot reinstall closed work; rejected replacement cannot strand the
surviving admitted route.

Creating support changes relay state itself; that must not revoke the requirement
authorizing it. Validate captured relay inputs at admission and the resulting
relay level at result projection. If a newly discovered live input advances
before its watcher exists, rejected evaluation retries without needing another
external wake. Query attach/detach uses retained request facts, not a fresh
callback/store evaluation.

### Offline, partial discovery, then online

`F0[A]` means `{kinds:[0],authors:[alice]}`. `I` is an indexer, `F` fallback.
Alice has a cached 10002 naming R1; Bob has no 10002. Filters here have no limit.

```text
app: subscribe F0[A,B]
  fava-subscriptions -> Events: read cached kind-0 results -> app immediately
  fava-subscriptions -> Outbox: cached 10002 -> selected A:R1, B still pending
  fava-subscriptions -> Relays: R1:F0[A] + I:F10002[A,B] support demand
  Relays connection owner: begin connects immediately; offline failures retry
  Relays REQ manager: grouping expires independently; due groups wait for ready

network returns -> existing connect / next retry succeeds
  connection readiness -> due REQs send; no new grouping delay
I: EOSE, no Bob list -> Relays finishes preceding event acceptance
  processed support response -> Subscriptions -> Outbox + routing composition
  Bob initially checked, uncovered -> select F -> retain F:F0[B]

later I: Bob 10002 names R2 (support REQ stayed live after EOSE)
  Relays -> fava::EventsAccess -> Events::accept -> support wake
  Subscriptions -> Outbox + composition -> ADD R2:F0[B], KEEP F:F0[B]

last query release -> release support + R1 Alice + F Bob + R2 Bob claims
```

The indexer demand shown above combines compatible support filters that arrive
inside one grouping window; otherwise there are separate support REQ IDs.
Fallback eligibility is per uncovered portion, after its applicable ordinary
initial checks finish. Alice's hit can start before EOSE; it does not suppress
Bob's fallback. Pending or failed discovery is not a successfully empty response.
The current read rule blocks fallback while applicable ordinary discovery is
failed or unfinished. A future deadline/escalation rule needs a separate decision.
Fallback supplies candidates; it does not sequence other routers. No pipeline
DSL is needed. Fragmentation preserves all other filter constraints; native
limited filters remain indivisible until their split-bound semantics are defined.

## Pending grouping and active coverage

These examples use the initial 20-ms engineering default, not a user-prescribed
numerical requirement. The original deadline seals the group even while offline.
`fava-subscriptions` retains two logical claims; `fava-relays` owns grouping:

```text
R1 already connected                         wire
0 ms   Alice -> pending g:F0[A], due=20 ms
5 ms   Bob   -> merge g:F0[A,B], same deadline
20 ms  g due + R1 ready -------------------> REQ g F0[A,B] NOW
drop A       g stays F0[A,B]                 no rewrite / CLOSE
drop B       last consumer ----------------> CLOSE g

R1 initially disconnected
0 ms   Alice demand -> connection owner starts connect NOW
5 ms   Bob joins pending g; deadline unchanged
ready at 10 ms -> send at 20 ms
ready at 80 ms -> group due at 20 ms; send immediately at 80 ms

Bob instead arrives 5 seconds after Alice
5 s    active g:F0[A] cannot cover Bob -> new pending h:F0[B]
5.020 s ----------------------------------> REQ h F0[B] on same connection
                                             g remains unchanged

Alice joins active g:F0[A,C]
       compatible coverage -> attach Alice consumer; no new REQ or timer
       Alice-only results derive from Events; Carol is not an Alice result
       original broad consumer leaves -> g stays until Alice also leaves
```

Author union and author-set containment are required when every other native
field is equal, with no response limit and compatible access. Keep consumer
filters separate from provider wire filters. Do not widen several fields into
an unintended cross-product, split a native limit, or add a general query optimizer.

The first arrival fixes a pending group's deadline; later arrivals never extend
it. Connection readiness does not skip or restart that window. An active covering
REQ takes precedence over forming another group. Once a REQ is sent, neither new
uncovered demand nor partial release rewrites its filters. Last-consumer release
cancels pending work or CLOSEs the entire sent REQ; it does not wait for EOSE.

Late attachment reuses existing acquisition and Events-derived values. Processed
initial-response history stays attributed to the provider and connection attempt,
not presented as a fresh EOSE. Cache presence alone does not prove response
completion. `only_from` still requires the qualifying Events-owned occurrence.
Terminal reads are fixed outcomes, not active coverage; ordinary wakes do not
reopen them or turn an additional view into fresh acquisition.

The existing relay read state makes both identities explicit: `id` and `filters`
describe the independent consumer; `provider` and `provider_filters` describe its
physical REQ. Both identities use `OperationId`; no new public ID type is needed.
Compatible consumers share the provider and its response history, not mutable
consumer filters or lifetime. Queries' processed-response facts retain the
provider attribution without depending on the Relays crate.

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
  requirements. REQ reuse stays within the same Relays and accepted-event domain;
  work feeding another Events owner is not this consumer's acquisition.
  Incompatible claims must not change each other's behavior.
- Preserve each consumer's initial-response and live-observation contract when
  attaching to existing work. Seeing an old EOSE does not by itself prove that a
  newly attached consumer's acquisition requirement has been satisfied.
- Keep connection reuse separate from REQ reuse. Different REQs can share a
  compatible connection without being merged into one subscription.
- Retaining a readable result need not retain active execution. A live handle
  may explicitly retain a claim; an immutable snapshot does not do so merely
  because it describes former work.
- Releasing one claim has no effect on other claimants. Releasing the final
  claim ends the resource requirement. After ordered cleanup, release the
  connection; do not invent zero-demand idle/retry work. A later bounded idle
  policy would belong to the connection owner, not to an operation or query.
- Owner shutdown ends admission and withdraws owned execution demands. Its
  completion contract must distinguish a cancellation request from actual task
  termination and resource release. Retained final observations must not
  silently keep the closed execution graph alive.

The selected shutdown surface is one verb:
`shutdown(&self) -> impl Future<Output = ()> + Send + 'static`. Calling stops
admission synchronously; awaiting proves owned work and its destructors finished,
including actual blocking jobs. The caller can obtain that future, drop owner
handles, then await it before reopening stores. Immutable final values remain
readable. Independent Events/Publications/Publication/store owners may still
retain a backend; completion does not revoke their ownership. The
[plan](resource-demand-plan.md#composed-shutdown-selected-contract-implementation-in-progress)
tracks implementation and real-backend proof separately.

Arbitrary authentication policies are not compatible merely because the relay URL
or currently required account matches. An explicitly non-authenticating profile
can share; unknown consent stays isolated until compatibility is represented.
Each physical session has one AUTH authority, including isolated sessions.
Independent same-event send episodes cannot share ambiguous event-ID-only OK
correlation, even sequentially on the same session. Isolate them unless a shared
delivery contract is explicitly designed; socket-write completion is not acceptance.

Record a write's admitted identity before transmission. Final REQ release must
preserve REQ-before-CLOSE ordering; dropping a future does not retract bytes
already handed to transport. A closing wire ID cannot be revived. Demultiplex
by connection instance and REQ ID; a slow event acceptance must not block all
other operation progress. Finite queues fail explicitly rather than silently
dropping events and reporting successful EOSE.

General authenticated compatibility, future discovery deadline/escalation, and
publication cancellation policy retain bounded decisions in
[the plan](resource-demand-plan.md#bounded-implementation-decisions-still-required).
They do not reopen the grouping, additive acquisition, or independent connection
demand behavior agreed above.

## Logical results and event memory

`fava-subscriptions::Node` is a current private implementation, not a required
architecture concept. Logical identity, evaluation, result membership, source
facts and independent app retention remain necessary. Physical REQ grouping and
wire identity belong to Relays. Separate query derivation from acquisition
admission/release; do not preserve the current bundle simply because it exists.

`QueryValue<T>` and `EventRecord` hold `Arc` payloads. Equal structural query
descriptions share a logical execution, so two observations do not inherently
copy the full event. But `Events::current` currently calls the store's `read`,
and Redb decodes the full snapshot into fresh event allocations on every read.
Distinct overlapping queries can therefore retain separate Alice payloads.

The target is one Events-owned immutable read/payload layer. Query results retain
shared event references plus their own membership and source metadata, not a
second event cache. Choose its concrete bounded residency/read mechanism through
[milestone 5](resource-demand-plan.md#milestone-ladder); prove it through the real
Redb-backed query path, including old retained snapshots and event replacement.

## Relationship to the implementation

The [resource ownership issue inventory](issues/README.md) records the current
gaps, source evidence, and observable criteria for resolving them. It separates
reproduced defects from structural gaps and unresolved admission concerns.

The working tree inspected on 2026-09-10 at `bdc0d1e` has retained operation handles and query
execution sharing, but does not yet implement this complete resource model:

| Current mechanism | Required architectural distinction |
| --- | --- |
| `Relays::read` and `Relays::send` start independent tasks that each connect through the transport. | Shared connection ownership must aggregate demand across compatible operations. |
| `Subscriptions` shares query nodes by `QueryId`; relay-read demand IDs incorporate the originating query. | Equivalent compatible relay REQs from independent queries must be shareable below query execution. |
| `DestinationProposal` carries a relay and reason; `Node::read_demand` expands the request's filters over selected destinations. | Routing composition must retain the association between each relay and its assigned filter fragments. |
| `PublicationsSnapshot::send_demand` exposes accepted events with waiting deliveries; the Fava attachment observes it. | Preserve this committed-demand boundary while separating operation retention, result retention, and pooled connection lifetime. |
| `Node` retains derived results and acquisition; Redb `read` fully decodes each snapshot. | Separate logical derivation from acquisition and share immutable Events payloads across overlapping results. |

The per-operation connection model documented in [Relays](relays.md) describes
the implemented stage. This document specifies the resource model it must evolve
toward. Existing [routing](routing.md), [subscription](subscriptions.md),
[authentication](authentication.md), and [publication](publications.md) behavior
must remain explicit during that change; passing isolated operation tests does
not establish shared-resource correctness.

## Observable acceptance criteria

The implementation must demonstrate these relationships through public operations:

1. Independent consumers share equivalent or author-covering REQs. Compatible
   pending author filters group on the original deadline; sent filters never
   rewrite. Removing one consumer preserves the group; removing the last ends it.
2. Multiple compatible REQs and sends share a connection. Completing one send or
   closing one REQ leaves the others working. Generic demand starts connecting
   immediately, independently of grouping; final demand and cleanup release it.
3. The Alice/Bob query creates the correct filter at each selected relay. A route
   hit adds its selected fragment before EOSE. Bob fallback waits for his relevant
   initial discovery; a later ordinary Bob route keeps fallback. Final logical
   request release removes all acquisitions, with attribution preserved.
4. Repeated readiness or change notifications do not duplicate a completed send
   or create another claim for an already-retained operation.
5. Incompatible authentication or response requirements do not share an operation
   in a way that changes either consumer's observable behavior.
6. Late results after withdrawal, logical-request replacement, reconnect, or shutdown cannot
   resurrect obsolete work. Completed outcomes remain attributable and readable
   according to their owner contracts.
7. Reentrant observation does not block an owner transition, concurrent admission
   cannot overwrite a newer level, and shutdown completion proves the documented
   resource release even while final snapshots remain held.
8. Local cached results arrive independently of route/network progress. The real
   Redb-backed overlapping-query path demonstrates shared event reads/payloads,
   without broadening narrow results or source/occurrence qualification.
