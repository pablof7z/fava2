# OWN-04: query demand changes before evaluation passes its final check

Status: open pending independent liveness verification and integrated acceptance.
The candidate separates admitted query work from outside-lock acquisition and
serializes route replacement/close. Focused routed and composed wire tests pass;
a newly discovered live input's lost-wake correction has worker-reported focused
proof, but final verification was interrupted. The baseline below does not prove every rejected evaluation
leaks a claim.

Contract: [query demand admission](../resource-demand.md#example-one-query-two-routed-fragments)
and [state, signals, and effects](../resource-demand.md#state-signals-and-effects).

## Baseline flow and evidence

This section describes `bdc0d1e`, before the current admission refactor.

In `fava-subscriptions`, [Node::recompute](../../../crates/fava-subscriptions/src/lib.rs#L1661):

1. Captures Events and relay levels, then evaluates the query.
2. Calls `sync_demand` for the resulting requests.
3. Builds the projected subscription state.
4. Checks whether captured Events, relay, and live inputs remain current.
5. Returns `false` if stale, without publishing that projected state.

[Node::sync_demand](../../../crates/fava-subscriptions/src/lib.rs#L1481)
replaces retained routes, installs `Node.demand`, and invokes `Owner::reconcile`.
[RelayLevels::reconcile](../../../crates/fava-subscriptions/src/lib.rs#L81)
can then create a retained `Relays::read` operation. Thus real execution demand
can change before the final check rejects the evaluation result.

Separately, [RouteRegistration::recompute](../../../crates/fava-subscriptions/src/lib.rs#L740)
does check generation and request epoch before installing a new route level,
then invokes reconciliation. That existing validation is important; this audit
does not claim routing calculations have no stale-result protection.

## Why the distinction matters

Some acquisition is intentionally needed before a query can produce its next
useful result. A newly admitted REQ also changes relay levels itself. Requiring
the entire reactive graph to stay unchanged until every effect finishes would
prevent useful progress.

The unresolved question is narrower: which captured inputs make a particular
demand valid, and where is that demand accepted as a local transition? If the
final check rejects the result projection, does the already-installed demand
represent a separately admitted, still-owned requirement, or a discarded
calculation that has nevertheless acquired resources?

The source makes those two interpretations difficult to distinguish. Retrying
evaluation does not by itself specify the lifetime or authority of interim work.
This is not proof that every rejected evaluation leaks a claim.

## Responsibility correction

Subscriptions owns query-derived execution demand. Make its admission boundary
explicit: validate the inputs relevant to the demand being admitted, install
the retained claim, and let the relay resource owner reconcile it. Result
projection and demand admission may be distinct local transitions if their
relationship is specified and observable.

Pure routing remains calculation. A route level is not permission to execute
after its owning request has closed or been replaced. Reconciliation must not
reconstruct demand from an obsolete owner generation.

The target is an accumulated acquisition set per logical request. Router updates
add selected relay/filter assignments; omission from a later preference level
does not withdraw an earlier claim, including fallback. Ending or explicitly
replacing the logical request releases its set. Separate this admission/lifetime
state from result derivation; the current private `Node` need not survive intact.
Keep one executor for app and supporting queries, and no physical grouping here.

Execution: [milestone 3](../resource-demand-plan.md#milestone-ladder). Admit a
desired-request level locally; owned reconciliation observes it and performs
resource work outside the transition lock. Keep existing handles through foreign
preparation, then install/retire through a short generation-checked transition.
Route replacement reservation, commit and close must share that transition;
neither late nor failed preparation may reinstall closed work or strand the
surviving route. The candidate passes focused reentry, failed-replacement,
supersession and close tests; see the
[current evidence](../resource-demand-plan.md#routed-acquisition-and-composed-wire-behavior-focused-candidate-proof).

Review rejected a partial approach that moved result notification outside a guard
but retained store/pending/input validation and `sync_demand`'s router/dependency
effects under other guards. A final epoch check cannot undo already-started old
work. The correction must separate responsibilities, not rename their locks.

## Closure criteria

- A controlled input change between calculation and admission demonstrates
  that an invalid candidate demand is rejected before acquiring resources.
- If demand is independently admitted before result publication, a test shows
  its owner, validity conditions, and withdrawal even when that result is discarded.
- Closing a query or replacing its logical request during evaluation cannot leave an
  unowned REQ or resurrect a released registration.
- A later ordinary route adds acquisition without releasing an already-acquired
  fallback; repeated proposals do not duplicate claims. Final logical release
  releases the whole set. Route preference and acquired work remain distinguishable.
- Initial acquisition can progress without waiting for global quiescence;
  self-generated relay changes do not cause endless evaluation churn.
- A newly discovered live input advancing during a rejected evaluation cannot
  lose its only wake before dependency observation is installed.
- Resource effects follow accepted demand, while coalesced wakes reread
  complete current levels. No imperative callback may secretly install
  another owner's private desired state.
- Derived result changes do not rewrite physical REQs; logical-query sharing and
  independent observer lifetimes still work after reducing the current `Node`.
