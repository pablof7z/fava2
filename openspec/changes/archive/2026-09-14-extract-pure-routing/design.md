## Context

see proposal.md. the current routing crate contains pure router functions and retained subscription execution. subscriptions defines route vocabulary. `compose_state` merges ordinary and fallback choices and also calculates an aggregate settlement result. this change separates these responsibilities rather than copying the old aggregate policy into a new contract.

## Goals / Non-Goals

**Goals:** pure typed routers, attributed destination selection, a directed dependency from subscriptions to routing to queries, and one owner of retained supporting work.

**Non-Goals:** publication completion, stronger absence claims from EOSE, new signing or scope policy, compatibility aliases, and new network execution.

## Decisions

### the typed Router contract

`Router` has an associated `Input` type. `reads(&RouteRequest)` declares an ordered vector of `Query<Self::Input>`. `choose` receives the request and the corresponding ordered `QueryResult<Self::Input>` values and returns a `RouteContribution`. every declared query has a slot even when unfinished or failed; an empty declaration means that this router requires no supporting read. using positions avoids imposing ordering/equality on arbitrary closures.

`reads` defaults to an empty declaration for both request variants. an empty ordinary or fallback proposal set is unresolved rather than proposed, while retaining its priority class. every empty-outcome constructor takes `ContributionMode` explicitly, including no-applicable-relay and not-seen-in-responses outcomes.

`RouteRequest` distinguishes immutable read inputs (filters and reference hints) from publication inputs (author, kind, tags and recipients). two variants preserve their real differences while sharing declaration/calculation methods. there are no separate publication-only query operations.

built-ins use native-event inputs. a custom router can use typed projections; multiple input forms can use its own ordinary Rust sum type. private erasure permits a heterogeneous configured router list without a generic Fava or an application-visible schema. inspection retains source associations, revisions and contributions; it does not promise universal serialization or rendering of arbitrary custom Rust values.

### vocabulary and execution have separate homes

`fava-queries` owns query descriptions/results. `fava-routing` owns `RouteRequest`, `RouteContribution`, contributor/target identities, destination reasons and pure route-result values. mutable route registrations, revision assignment, supporting subscription handles and observation tasks belong to `fava-subscriptions`.

move the retained implementation out of routing before reversing the Cargo dependency. move routing value definitions and all their imports in the same buildable migration. do not leave re-exports, add a route-types crate, or introduce a generic route-state parameter to preserve an old dependency.

### composition reports choices, not completion

one pure `compose` operation takes attributed contributions and selects destinations. preserve the current request-wide rule: if any ordinary contribution selects a destination, use ordinary destinations; otherwise use fallback destinations. merge equal relay destinations while retaining all selected reasons and contributors.

retain each contributor's proposed targets separately from the final selected set. do not derive a second merged target summary that appears to promise use of a fallback relay suppressed by the request-wide rule. do not calculate a global `Settled`/`Finished`/success result here. a contribution is what a router proposed; the selected destinations are what the composition chose.

### retain facts without inventing absence

an accepted applicable relay list can choose destinations. an accepted list without an applicable relay is different from not seeing a list. when the relevant initial responses finished without an accepted list, report that the list was not seen in those responses, not that those relays contain none. unfinished reads, failed reads and no attempted supporting reads remain unresolved, with their original outcomes available.

current activity and initial-response history remain separate in `QueryResult<T>`. aggregate initial-work completion, if needed by a consumer, belongs to retained execution, not pure selection; publication policy remains outside this change. migrate the existing publication adapter using the actual selected destination set, without adding a discovery-success prerequisite or changing durable intent.

### subscriptions retains ordinary queries

the subscription owner executes each declared support query through its normal query path, observes its accepted result and recomputes the affected contribution on changes. it also owns removal of superseded supporting work. callbacks and external work run outside owner locks; obsolete evaluation generations cannot replace newer route results.

support acquisition must be explicitly sourced in this first contract, preserving the existing finite bootstrap restriction. this is a deliberate limitation to avoid routing recursively requiring its own unresolved route; it is not a private reader. validate the declaration before opening support work. local-only support is allowed. general recursive routing is not added here.

private value erasure preserves the original `QueryId`; typed app views and router support therefore retain one identity-keyed executor in either attachment order. attaching or finally detaching a typed view changes retained demand from the published request level without callback or store reevaluation. typed-view closure is synchronous during final-owner shutdown and does not depend on a forwarding task running later; releasing an app registration from that closed path does not reacquire query evaluation. input and owner observer task installation rechecks closure under the task-slot lock, so close either drains the installed handle or the installer rejects and aborts it after unlocking; removed input handles are also aborted only after extraction. `declared_event_sources` and `declares_routed_source` describe only statically declared leaves; concrete event requests generated during evaluation are checked separately so `query_map` and later live branches cannot acquire routed support demand. retained calculation captures complete support levels and publishes only while every capture remains current. request replacement advances an invalidation epoch before declaring the replacement so an in-flight old calculation cannot publish while replacement waits for the route evaluation mutex.

`DestinationReason` is defined only by routing. Publications stores that same enum and preserves its existing durable numeric encoding.

router configurations and retained work are extracted from owner locks before their destructors or task aborts run, permitting destructor reentry through the public installation path. route registration rechecks shutdown while holding the route registry lock; a registration that completes after shutdown drained the registry is closed immediately and releases its supporting work.

explicit destinations bypass router invocation. this lower-level bypass does not authorize invalid app requests: the agreed error for explicit-empty publishing and relay-enabled reads remains an app-boundary constraint. do not introduce a contradictory empty-publish acceptance scenario.

### honest dependencies

`fava-routing` imports `fava-queries` and native/value types; it does not import subscriptions, publications, accounts or relays, create tasks, or use watch channels. notification libraries can still appear transitively through query/value dependencies. test construction/calculation without an executor and enforce owner dependency direction, not an impossible transitive Tokio ban.

## Risks / Trade-offs

- [migration breadth] → move execution, vocabulary and consumers as one coordinated buildable change, with no compatibility phase exposed to callers.
- [inspection of arbitrary inputs] → retain typed calculation inputs privately and factual public provenance; do not demand serializers from custom routers.
- [existing assertions encode aggregate policy] → replace assertions about old global settlement/absence with explicit response-outcome checks; preserve actual destination-selection regressions.
- [shared files] → implement after query descriptions; serialize changes to subscriptions and Fava against relay I/O.

## Migration Plan

use the query packet's established result contract; migrate the Router trait and built-ins; extract pure destination composition; relocate retained execution and observation to subscriptions; migrate Fava's existing publication adapter; remove obsolete imports, duplicated aggregation and re-exports. update Cargo/Bazel and verify pure calculations plus live recomputation. no store or publication lifecycle migration.
