## Context

see proposal.md. subscriptions currently combines query descriptions, evaluation, pending projection and route attachment. the original extraction draft exported the old language unchanged and placed routing state in the new crate. this revision replaces that language and supplies the accepted-result boundary that routing actually needs.

## Goals / Non-Goals

**Goals:** one typed inert language used by apps and routers; executable through the existing subscription owner; a complete accepted-value/source-outcome input for pure calculations.

**Non-Goals:** final mixed pending-result presentation, new Scope defaults/names, new receipt-only membership, pending origin rules, new session APIs, recent-check reuse, publication preparation/retirement, or a second executor.

## Decisions

### one Query<T>, not three public languages

`fava-queries` owns `Query<T>`. ordinary event leaves produce native Nostr events accepted by Events; fixed and live inputs describe caller-supplied values. typed transformations consume the preceding typed values. event interpretation never receives unsigned drafts. preserve native filters, per-leaf source choices and the existing relay-document author qualification needed by simple-groups, using typed descriptions rather than application-visible schema fields.

apps and routers use the same constructors/composition rules. Fava's query entry point supplies its existing captured settings; protocol helpers return the same `Query<T>`. this change does not publish new `Scope` fields or change `scoped(Scope { ... })` into chained source setters.

remove public `ReactiveQuery`, `TypedQuery`, selection/template/value-schema construction and projection registration as consumers migrate. runtime lowering may be private implementation machinery, but it must not survive as a second public DSL or a special router construction path.

### inert identities and typed transformations

constructing/cloning a description starts no queries, routing, subscriptions, I/O or tasks. clones preserve description and callback identity. fixed normalized descriptions can share execution; arbitrary callbacks use process-local identity, not behavioral equality. callers' output types need no serialization, ordering or equality implementation just to be queried.

`filter_map` preserves zero/one output and `flat_map` zero/many outputs with their source associations. transformations of typed values remain typed; event-derived outputs retain the originating accepted record. fixed/live inputs retain their own input identity/revision instead of inventing an event. author constraints specifically union/deduplicate public keys. a missing selected key suppresses only its branch.

nested source choices are captured at each query, including default choices. an outer query never rewrites an inner query's sources. opaque live inputs are read and observed only when execution retains the query.

### QueryResult<T> is supplied here

`QueryResult<T>` is an immutable accepted-value view with values, associations and source outcomes. its backing values are shared so snapshots can be retained without adding a Clone bound to arbitrary transformed T. it contains no publication handle or unsigned draft. it does not claim that every value originated in an event: fixed/live values and existing document-derived inputs retain their own associations.

associations identify contributing query/input and, for event-derived values, accepted records and their actual relay occurrences. intended publication destinations are not occurrences.

source records preserve source kind/identity, input or attempt revision, and operation-specific outcomes. a relay's pending initial response, processed EOSE, refusal/authentication block, interruption and failed local acceptance remain distinguishable. an initial response ending and a later stopped connection are independent facts; do not overwrite the former with an undifferentiated `Stopped`. store read failure is not an empty successful store result. document-read outcomes and live-input closure are not fabricated relay EOSEs. these are per-source records, not a global Ready/Incomplete reducer.

this packet creates these ordinary query value types in `fava-queries`; routing imports them unchanged. no `RouterState<S>`, `AcceptedSnapshot` alias or unspecified future accepted-result change is needed.

### one retained execution path, with pending behavior preserved

Subscriptions interprets `Query<T>` and publishes immutable accepted results from its normal evaluation. the existing subscription snapshot retains its public pending observation through the existing borrowed pending slice, while matching and accepted-publication bookkeeping remain private. its public accepted portion supplies `QueryResult<T>` through `accepted().values()` as the single accepted-result path. routers receive that portion from the same retained execution, not another query API or a second accepted-event database. this packet does not invent a new pending container or select a final mixed-result decision.

adapt query handles to `snapshot()` / `live()` using `fava-live`. another live view retains the same registration with a separate cursor, not another query. identical concurrent subscriptions atomically select one registry node, then perform store work and callbacks outside the registry lock. evaluations publish serially; each live input is captured as one coherent value/revision/closure level, and captured Events, relay/routing and live-input levels are revalidated before publication. if an input advanced during evaluation, that result is rejected and the queued wake recomputes the latest level. initialization reevaluates synchronously after its own demand setup advances a source, so `subscribe` returns the first coherent source level rather than the empty constructor default. closing the final public owner freezes the existing retained in-memory level and closes its views; retained views and snapshots do not keep a store, executor, or configured-routing cycle alive. this is not a promise of whole-Fava store recovery.

### staged routing migration without a cycle

first migrate the current routing declarations/results to `Query<T>` / `QueryResult<T>` while its retained implementation still resides in routing. existing built-ins can use native-event results at this step. do not claim that routing's subscription dependency disappears yet: `extract-pure-routing` owns that subsequent move.

route-state types stay where they currently are during this packet; the routing packet moves them directly to routing after moving execution to subscriptions. query descriptions never import them. this keeps each intermediate crate graph buildable without compatibility re-exports.

### native filters are descriptions, not new validation policy

preserve supplied filter contents, including search/extensions. this packet implements no new search executor. at execution, keep unsupported operations explicit rather than ignoring their constraints or reporting broad results. zero author values mean no matching authors; they never lower to an omitted, unrestricted author constraint. do not copy legacy constructor refusals into protocol claims.

## Risks / Trade-offs

- [cross-crate representation] → the evaluator may read a description representation, but apps and routers construct only the one typed language. do not require callers to register an interpreter or projection.
- [arbitrary T] → share immutable results and track source associations; do not add universal equality/serialization requirements to make indexing easier.
- [snapshot cost] → adapters share accepted records and existing immutable results. they do not reread stores or clone all event contents solely to supply routers.
- [dependencies] → depend on `fava-live`, `fava-events` value types and native protocol types; do not depend on subscriptions, publications, accounts, relays or routing. Tokio may occur transitively through existing dependencies; no executor is required for construction.

## Migration Plan

implement after the observation primitive and autonomous relay I/O. use its public retained document/read snapshots, which preserve initial-response and acceptance outcomes even when notifications coalesce; do not infer missing history from an older adapter's last phase. this order serializes shared subscriptions/Fava edits. introduce the language and result contract, migrate the real subscription evaluator, protocol helpers and current router inputs, then remove old public constructors/imports. preserve pending behavior and unsupported-execution honesty with regression tests. update Cargo/Bazel together. no new API-only mock, storage migration or speculative benchmark suite.

## Shared interfaces

`extract-pure-routing` receives exactly `Query<T>` and `QueryResult<T>`. a router declares an ordered vector of typed queries; the retained owner supplies one result slot per declared query in that order, including unfinished/failed slots. correlation does not require ordering arbitrary closures or output values. public whole-app pending presentation is not determined by this input view.
