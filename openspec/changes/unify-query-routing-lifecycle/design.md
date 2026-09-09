## Context

see proposal.md for motivation. current source has `Router` declaring `Query` values and consuming `RawSubscriptionState`, while `Route` and `PublicationRoute` retain `RawSubscription` handles in `crates/fava-routing/src/lib.rs`. route grammar and query execution coexist in `crates/fava-subscriptions/src/lib.rs`. `crates/fava/src/lib.rs` translates read/send demands and routing reasons. relays currently emits effects; WebSocket owns both socket execution and frame vocabulary.

reference contracts are in the unarchived `complete-architecture-contracts` change, particularly `inspectable-routing`, `integrated-reactive-subscriptions`, `subscription-source-knowledge`, `routed-publication-delivery`, and `owner-driven-progress`. main `openspec/specs/` is empty. current workspace contains unrelated uncommitted changes, including completed account-persistence removal; this change must not restore or modify that work.

## Goals / Non-Goals

**Goals:** one query language, one retained execution path, one route composition, autonomous relay work, readable current state, and a directed crate graph. support both app queries and publication discovery without introducing publication dependencies into query descriptions.

**Non-Goals:** compatibility aliases, recursive routed support, new account/signing APIs, account persistence, protocol event-construction cleanup outside authentication, a general workflow runtime, storage-format resets, or a generic dependency-injection framework.

## Decisions

### 1. Separate immutable query values from execution

introduce `fava-queries`. it owns `Query`, `EventSelection`, `ReadRelays`, `RoutedRead`, `QueryError`, `QueryValue`, `ScalarKind`, `ValueField`, `BoundMatch`, `ValueSet`, `TemplateReadRelays`, `EventSelectionTemplate`, `SelectionFamily`, `ReactiveQuery`, `TypedQuery<T>`, and `Projection<T>`. these existing names describe different compositional operations; retain them initially rather than force a wholesale syntax redesign into an ownership change. `AcquisitionKey` becomes private execution bookkeeping, not a public query concept.

new public `QueryResult` contains accepted event matches, source knowledge, and a result revision. new `QuerySource` and `QuerySourceState` describe acquisition progress using immutable values, not relay runtime phases or handles. `ReadRelays` keeps routing choice distinct from occurrence restrictions; `RoutedRead` contains immutable hints only and imports no routing implementation.

`fava-queries` can use immutable accepted-event values from `fava-events` and Nostr values. it has no dependency on `fava-subscriptions`, `fava-publications`, `fava-relays`, `fava-routing`, or a task runtime. no task or signal originates here.

refinement of the chat sketch: pending publications do not move into `QueryResult`. `SubscriptionState<T>` retains pending publications separately, alongside its accepted `QueryResult`, using the existing `PendingProjection` and `PublicationId` from publications. routers consume the accepted portion of the same ordinary retained answer; pending lists never determine routing. this avoids moving publication identity into a query crate or creating a query/publication dependency cycle. typed projections keep their existing accepted/bound-match semantics; pending display remains separately inspectable.

alternative rejected: a common-types crate containing runtime snapshots and publication-owned structures merely moves the cycle. a second router-only query language is also rejected.

### 2. Routing is a pure calculation

`fava-routing` depends on `fava-queries`, not subscriptions or publications. its public vocabulary is:

| proposed export | responsibility |
| --- | --- |
| `Router` | declares supporting queries and computes one attributed contribution from their complete accepted answers |
| `RouteRequest` | immutable read filters/hints or publication author/kind/tags/recipients |
| `RouterId` | stable configured router identity |
| `Destination`, `DestinationReason` | one destination vocabulary for reads and publications |
| `RouteResult` | composed destinations, resolution, progress, exact router inputs, and failures |
| `RouteContribution`, `RouteTarget`, `RouteTargetResult`, `RouteTargetState`, `RouterState`, `RouteProgress`, `RouteFailure` | retain attribution and uncertainty independently of execution |

`Router` exposes `reads` and `choose` taking `RouteRequest`; replace paired read/publication methods, `RoutedWrite`, and `RoutedPublicationDescription`. one `compose` function combines contributions. no watch channels or Tokio tasks belong here.

retain the resolution matrix from existing routing contracts: accepted applicable list = chosen; accepted list with no applicable relay = known empty; pending required source = unsettled. without an accepted list, pending sources mean unresolved/unsettled; nonempty all-live sources mean absent-from-sources/settled; stopped with no pending means unresolved/settled; no sources means unresolved/unsettled. settled is initial-source progress, not permanence. fallback is eligible whenever ordinary contributions have no choice, even while discovery waits.

destination reasons distinguish explicit, app, hint, fallback, author outbox, and recipient inbox. router attribution remains available independently of reason. ordinary static and fallback implementations can share private calculation code without a new public configurable abstraction or a mandatory crate merger.

all support acquisition is explicit. reject any routed supporting selection before attachment; local-only support uses an explicit empty relay set. this preserves the established bootstrap rule and removes the need for recursive routing detection. explicit app acquisition and explicit publication destinations bypass routing, including empty sets.

### 3. Subscriptions owns live queries and routes

`fava-subscriptions` depends on queries, routing, events, accounts, publications, and relays. it owns shared evaluation nodes and supports two retained operations: `Subscriptions::subscribe` and `Subscriptions::route`. the latter returns one public `Route` type for both read and publication requests. publication requests remain immutable; reactive read replacement preserves route identity and swaps prepared dependencies atomically.

public runtime exports are `Subscriptions`, `Subscription<T>`, `SubscriptionState<T>`, `SubscriptionRevision`, `Route`, `RouteState`, `RouteId`, and `RouteRevision`. untyped subscriptions use `Subscription<QueryResult>` rather than an additional `RawSubscription` lifecycle. query description and projection types have one home in queries, not compatibility re-exports here.

`RouteState` adds retained identity/revision to routing's `RouteResult`. it retains each router's exact declared queries, their revisions, and attributed outputs. source inspection uses `QuerySource` values plus retained route inspection; transport diagnostics are inspected through relays rather than copied into query values.

all app/support queries use the same node registry and relay work path. projection closures are not part of query identity; distinct projections share underlying accepted evaluation. dependencies are prepared before replacing active work; failures retain the old complete snapshot. a work generation rejects stale completions without becoming a new logical identity. handles release only their own contributions; final release tears down unreferenced dependencies. tasks use weak ownership or explicit cancellation, never a strong-reference retention cycle.

alternative rejected: keeping a second subscription-owning runtime in routing would leave duplicated lifetimes and read/publication paths even after types move.

### 4. Notifications wake; snapshots describe

all new retained handles expose `current()` and `subscribe_changes()`. subscriptions use `watch::Receiver<SubscriptionRevision>`, routes use `watch::Receiver<RouteRevision>`, and relay handles use `watch::Receiver<RelayRevision>`. each snapshot carries the matching revision. each observer owns a receiver; do not hide one shared mutable receiver behind a cloneable handle or add a competing `changed()` convenience lifecycle.

the observer subscribes before its initial read. producers serialize a local state update, install its new revision, then notify. an observer that sees a revision already represented by `current()` can await the next change. notification coalescing is harmless because current state remains complete. revision tokens are scoped to their owner; equal numbers from different owners do not imply equality.

derived snapshots expose the input revisions represented. there is no cross-owner atomic transaction or claim of a globally simultaneous snapshot. changes during evaluation invalidate or schedule another pass; they cannot be silently marked consumed before being represented. failures are snapshot states, not only return values or logs. shutdown closes watches; observers can distinguish closure from an unchanged snapshot.

only affected dependencies recalculate. an unchanged derived result or already-committed destination creates no new semantic revision; repeated wakes are idempotent and cannot form a publication/route feedback loop. deadlines, expiry, backoff, and debounce are legitimate time-based work; no timer reconciles snapshots or polls availability.

### 5. Relays owns concrete work and its physical execution

`fava-relays` exports `Relays`, `RelayRead`, `RelayReadState`, `RelaySend`, `RelaySendState`, `RelayState`, `RelayRevision`, and the existing connection/document/authentication inspection types where they convey app-meaningful state. `Relays::read` accepts a concrete relay and filters; `Relays::send` accepts a concrete relay and signed event. each handle observes one logical operation. logical identity survives reconnects, while internal attempt identities qualify completions.

read phases distinguish connection/authentication waiting, initial acquisition, live operation, and termination. send phases distinguish connection/authentication waiting, awaiting acknowledgement, and terminal outcomes. errors preserve transport failure versus relay refusal. compatible read batching and sharing remain relay-owned; subscription contributor sets do not cross this boundary.

remove public `ReadDemand`, `SendDemand`, their numeric cross-owner wrappers, and app-facing `Effect` draining. retain internal command queues where needed to drive asynchronous work. protocol deadlines execute within the retained relay runtime; slow socket, HTTP, policy, acceptance, and signing work runs outside state locks. cancel unneeded deadlines when the final demand ends.

move frame vocabulary and Nostr frame encode/decode into `fava-relays`; it defines the transport contract as WebSocket text exchange, disconnect, and failure. `fava-transport-websocket` implements that contract and depends on relays, not vice versa. configure the concrete implementation once in Fava assembly. use an owned HTTP client for relay documents rather than adding a public HTTP abstraction solely for a single implementation; tests use real local HTTP fixtures. choose the client during implementation consistent with workspace/MSRV constraints.

relays uses shared `Events` and `Accounts` handles for acceptance and signing. it constructs unsigned NIP-42 authentication events; those answers are neither publications nor accepted ordinary events. policy consent and exact account choice remain explicit, with compatible work separated by account as today. no signer API redesign is included.

accept incoming events through `Events`. preserve ordering between event frames, acceptance completion, and EOSE: initial convergence waits for preceding acceptance outcomes, without delaying unrelated connections. state transitions reject stale connection/challenge completions.

### 6. Fava assembles; publications retains durable meaning

keep publications independent of subscriptions. it can depend on pure routing and query values. remove `PublicationRouter`, `RoutedPublicationRoute`, `RoutedPublicationRouteState`, `PublicationRouting`, and `PublicationRouteAdapter` rather than replace them with another trait pair.

Fava owns a small reactive attachment between publications and subscriptions: read the current accepted publication intents at attachment, retain `Subscriptions::route` for each eligible routed publication, and commit acquired destinations through publications' mutation API. explicit destinations bypass routes. publication materialization remains publications-owned. route requests for accepted publication intent are immutable. route disappearance does not withdraw destinations already committed to its ledger.

Fava likewise retains relay send handles only for accepted events and waiting deliveries whose destination commit has succeeded. it serializes attachment-table changes, so simultaneous route/publication wakes cannot attach duplicate sends for one `(PublicationId, relay)`. its table is a derived association from `(PublicationId, relay)` to a handle, not a second delivery ledger. it watches owner changes, records terminal relay outcomes through publications, and releases them only after successful durable acknowledgement. a store failure leaves the publication failed and the unrecorded outcome retained until explicit teardown; restart still derives unfinished intent from durable state. there is no persisted relay attempt identity or raw numeric conversion.

terminal results remain readable while their send handle is retained. Fava keeps its handle through the durable commit, including on store failure, and releases it after successful recording or explicit assembly teardown. dropping an observer clone cannot release Fava's handle. no second acknowledgement API or exception to last-handle cleanup is needed.

this attachment is assembly work: it invokes public operations and watches public snapshots; it does not calculate destinations, sign protocol events, or run protocol retries. remove eager/manual cross-owner demand reconciliation APIs after migration.

## Risks / Trade-offs

- extracting query values can accidentally import publications through pending values → keep pending state in subscription snapshots and inspect accepted query results separately.
- moving route execution can break exact source attribution or prepare/swap semantics → retain normalization, contributor sharing, input revisions, and stale-generation tests before deleting old paths.
- one query vocabulary crate adds a concept → it removes reverse runtime dependencies and is used by both routers and app query construction; do not add a generic common-types crate.
- autonomous I/O expands relay runtime responsibility and concurrency → test slow signing/HTTP/acceptance independently, keep all external waits outside locks, and prove cancellation.
- watches can coalesce or race reads → subscribe-before-read plus revisioned snapshots; stress attachment during updates and shutdown.
- per-node tasks or broad wakes can make a correct design expensive → preserve indexed invalidation, count shared reads and route evaluations in deterministic tests, and add no periodic tasks. a source change costs affected query evaluations and their dependent routing calculations, not a whole-workspace scan.
- a storage failure retains completed send handles → the failed publication remains visible and explicit assembly teardown bounds retention; never claim exactly-once network delivery.
- current unarchived specifications encode old API ownership → update affected canonical docs during implementation, reference this change as the replacement contract, and leave unrelated completed change artifacts untouched.

## Migration Plan

1. establish the new dependency graph and immutable query vocabulary, with compile checks prohibiting reverse owner dependencies.
2. replace routing with pure declarations/calculation and move retained routes into subscriptions; migrate all routers together.
3. add retained relay operations and invert the WebSocket dependency; connect real I/O, event acceptance, and authentication.
4. migrate Fava/publication attachments, consumers, examples, Cargo/Bazel declarations, and documentation; delete superseded public types and methods with no aliases.
5. prove semantics, concurrency, lifecycle cleanup, real HTTP/WebSocket integration, and publication restart ordering before accepting the cutover.

no persisted-publication format change or reset is required. rollout is one source-breaking workspace cutover. rollback reverts only this implementation's changes; it does not reset unrelated work or persisted user events/publications. planning creates no implementation changes.
