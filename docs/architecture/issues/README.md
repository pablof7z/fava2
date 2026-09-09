# Resource ownership issues

These findings compare the working implementation with the intended
[resource demand and ownership contract](../resource-demand.md). They are an
architecture audit and resolution criteria, not implementation changes or an
approved set of new APIs.

Reviewed: 2026-09-09. Source references describe the working tree, including
uncommitted implementation changes, on top of `9147139b61f67d059fc9cc31b6e92a158db20bf7`.
That commit identifies the ownership document, not an immutable implementation
snapshot. Recheck the named methods before using line links after further edits.

## current disposition

OWN-01 through OWN-03 have production corrections in `5eb8bfb` and ordinary
regressions in `7cc72f2`. the documented workspace checks and 35/35 uncached
Bazel targets passed. that does not finish this audit's closure criteria:

- OWN-01 still needs focused synchronous reentry checks on Events/Publications
  failure notifications and applicable closure/destruction paths.
- OWN-02 still needs controlled concurrent successful admissions and concurrent
  admission versus delivery progress, checking current and durable state.
  the existing freeze regression's large payload helps expose the old window;
  its rendezvous does not prove the competitor entered that window.
- OWN-03 still needs focused repeated-wakeup/nonconflicting-acceptance checks.
  delayed handoff, obsolete results after failure, and failed progress after
  Events acceptance already have passing tests.

OWN-04 through OWN-10 have no implementation correction from this work.
the three implementation tasks were closed against narrower verification than
this audit required; their verification steps have been reopened. the findings
below describe the original audit, not an assertion that the corrected lock
boundaries remain unchanged.

## Original finding

The direction is already visible: consumers request reads and sends, routing is
pure, Events owns accepted event truth, and Publications exposes committed send
demand. Signals and retained handles already exist.

The missing pieces are more specific: local transitions can execute observers
or another owner while locked; publication admission has a serialization gap;
query-demand admission is insufficiently explicit; and operation-local relay
tasks do not yet implement shared resource ownership. The publication delivery
attachment also starts demand without reconciling its withdrawal. Adding more
signals alone does not resolve those problems.

## Inventory

All entries are open. Evidence strength and kind are deliberately separate.
“Structural gap” means a mismatch with the intended architecture, not necessarily
a broken promise of the currently documented per-operation implementation.

| ID | Issue | Kind and evidence |
| --- | --- | --- |
| [OWN-01](owner-notification-reentrancy.md) | Owner transitions synchronously wake reentrant observers while locked | implementation corrected; success-path reentry, destructor and notification tests pass; failure/closure verification remains. |
| [OWN-02](publication-admission-serialization.md) | Publication admission unlocks before installing committed state | implementation corrected; an observed before/after freeze regression exists, with a timing limitation; controlled success/admission-versus-delivery verification remains. |
| [OWN-03](publication-events-handoff.md) | Publications calls Events while holding its own transition lock | implementation corrected; cross-owner reentry/delay, obsolete-result and failed-progress tests pass; repeated-wakeup verification remains. |
| [OWN-04](subscription-demand-admission.md) | Query evaluation changes execution demand before its final consistency check | Admission-contract concern; source-confirmed ordering, harmful stale network trace not demonstrated. |
| [OWN-05](connection-demand-ownership.md) | Each relay operation owns a separate connection lifecycle | Structural gap; source-confirmed independent connection paths. |
| [OWN-06](relay-request-sharing.md) | Read sharing follows originating query identity, not compatible relay work | Structural gap; source-confirmed registration keys and operation creation. |
| [OWN-07](routing-filter-fragments.md) | Routing selects destinations without preserving filter assignments | Structural gap; source-confirmed route representation and filter expansion. |
| [OWN-08](shutdown-resource-release.md) | Shutdown requests cancellation without acknowledging resource release | Lifecycle-contract gap; source-confirmed, historical Redb reopen failure, current reopen guarantee unproved. |
| [OWN-09](connection-authentication-state.md) | Connection authentication state is embedded separately in read/send loops | Consequence of OWN-05; source-confirmed structure, not a newly demonstrated authentication bug. |
| [OWN-10](publication-demand-withdrawal.md) | Delivery attachment starts sends but does not reconcile disappearing demand | Architectural lifetime mismatch; source-confirmed, failure/withdrawal trace not yet reproduced. |

## Suggested resolution order

1. Establish sound local transitions: resolve OWN-01 and OWN-02 together so
   moving notifications out of locks does not introduce stale state publication.
2. Make effect admission and completion explicit at the existing owner
   boundaries: OWN-03, OWN-04, and OWN-10. Separate valid local demand transitions
   from discarded calculations, and withdraw execution when its requirement
   ends; do not require global graph quiescence.
3. Design the shared relay resource boundary as one coherent change:
   OWN-05, OWN-06, and OWN-09. Operation sharing, connection sharing, and
   authentication compatibility have different identities and lifetimes.
4. Preserve relay/filter assignment through routing and admission: OWN-07.
   Test this together with shared reads before claiming the Alice/Bob example.
5. Apply OWN-08 throughout those changes. Define shutdown completion early;
   prove release for the completed owner graph before building higher-level work.

Each linked issue specifies observable closure criteria. A moved method, new
struct, passing isolated operation test, or private candidate patch is not enough
to close an architectural entry.

## What this audit does not claim

- The ordinary publication path does not send before its required durable
  demand exists. Preserve that boundary while fixing admission serialization.
- Calling another owner's public API is not itself forbidden. Calling it from
  inside a transition lock is the execution-coupling problem identified here.
- No literal reference counter, global event bus, global transaction, generic
  demand framework, or additional public owner is prescribed.
- Current route observers listen for shutdown, and internal subscription
  execution uses a weak owner reference. Older leak/cycle findings are not
  asserted against this snapshot.
- Publication cancellation policy and more ambitious overlapping-filter
  optimization remain separate design decisions, not presumed existing bugs.

## Original audit verification limits

This pass reread the named source paths. It did not rerun the workspace or E2E
suites. The earlier public-API reentrancy probe is described in OWN-01; a fresh
attempt on this pass failed before executing the probe because cached `cc`
dependency source files were missing. Historical spike results are explicitly
distinguished from the current lifecycle proof. No implementation fix is
included in this inventory.
