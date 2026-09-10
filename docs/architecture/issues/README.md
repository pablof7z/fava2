# Resource ownership issues

These findings compare the working implementation with the intended
[resource demand and ownership contract](../resource-demand.md). They are an
architecture audit and resolution criteria, not implementation changes or an
approved set of new APIs.

Implementation is now authorized under the existing resource-demand direction.
[The milestone plan](../resource-demand-plan.md) is the execution handoff, not a
second tracker. OWN-04–OWN-10 below incorporate the settled routed-REQ Pad rev14:
immediate generic connection demand, fixed-deadline pending grouping, active
coverage, additive author fragments and retained fallback. Their implementation
and final evidence are now recorded below; the original audit itself was not
test proof.

Original audit: 2026-09-09. Its source references describe that working tree, including
uncommitted implementation changes, on top of `9147139b61f67d059fc9cc31b6e92a158db20bf7`.
That commit identifies the ownership document, not an immutable implementation
snapshot. Recheck the named methods before using line links after further edits.

## current disposition

**OWN-01 through OWN-10 are closed on their stated criteria. OWN-11 remains open.**

The demand migration is committed in `380716b`, `3e38315`, and `04df027`.
Final stable gates passed 283/283 workspace tests, 6/6 doctests, strict Clippy,
formatting, build parity and 38/38 uncached Bazel targets, including all nine E2E
apps. [Evidence by responsibility](../resource-demand-plan.md#final-integrated-acceptance)
includes physical acquisition/release, real Redb reopen, shared-provider identity,
AUTH interaction, fallback retention and request replacement.

[OWN-11](publication-uncertainty-authority.md) records the separate inherited
`Unconfirmed -> Stopped` policy-authority mismatch. It was not silently changed
or hidden by closing OWN-10's lifetime criteria. The whole foundation is not
declared complete while that decision remains unresolved.

## Historical OWN-01–OWN-03 acceptance

the final corrected tree passed the documented default workspace nextest run,
Cargo doctests, formatting, Clippy, build parity and 35/35 uncached Bazel targets,
including all nine apps. independent reviews checked the original closure
criteria, not only the selected regression count.

- OWN-01: success/failure reentry, signer destruction, delayed/coalesced
  notification behavior and Events observer closure are covered. additional
  routing-policy and retained-route retirement deadlocks were reproduced and
  corrected in `4b1936a` and `2a39a75`. losing route work retires unlocked without
  replacing the installed identity or contributing demand.
- OWN-02: `7d2b51d` adds one test-only admission pause and controlled concurrent
  admission/admission-versus-delivery cases. exact current and durable state
  checks pass. identical tests on preserved historical Publications source
  fail after competing public calls actually return inside the unprotected
  commit/install interval; source parity was independently checked. this is
  stronger than the earlier large-payload freeze regression, whose scheduling
  limitation remains recorded.
- OWN-03: ordinary tests cover reentry, delayed handoff, repeated nonconflicting
  acceptance, obsolete results after failure and failed progress after Events
  acceptance without uncommitted demand. returning results are validated.

historical before proofs are retained in Git: `4368393` on
`proof/own02-before` and `83e41b8` on `proof/own01-route-before`. these branches
are deliberately failing records, not production work to merge. their notes
state the exact source and failure boundaries.

the earlier closure was premature: verification steps were reopened, missing
checks added, and the additional retirement defects fixed before this closure.
That earlier phase did not add connection/REQ sharing, filter-fragment routing,
demand withdrawal or shutdown completion; those were subsequently verified under
OWN-04 through OWN-10 as recorded above.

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

OWN-01 through OWN-10 are closed; OWN-11 remains an explicit decision.
Evidence strength and kind are deliberately separate.
“Structural gap” means a mismatch with the intended architecture, not necessarily
a broken promise of the currently documented per-operation implementation.

| ID | Issue | Kind and evidence |
| --- | --- | --- |
| [OWN-01](owner-notification-reentrancy.md) | Owner transitions synchronously wake reentrant observers while locked | closed; success/failure reentry, closure, monotonicity and both routing-retirement corrections verified. |
| [OWN-02](publication-admission-serialization.md) | Publication admission unlocks before installing committed state | closed; controlled before/after admission ordering and exact current/durable preservation verified; earlier freeze-test timing limitation retained. |
| [OWN-03](publication-events-handoff.md) | Publications calls Events while holding its own transition lock | closed; cross-owner reentry/delay, repeated acceptance, obsolete-result and failed-progress behavior verified. |
| [OWN-04](subscription-demand-admission.md) | Separate logical derivation from retained acquisition | closed; controlled physical admission/discard/close witnesses, route races and lost-wake regression. |
| [OWN-05](connection-demand-ownership.md) | One compatible connection owner | closed; shared REQ/send lifetimes, backoff joining, final release and bounded pressure. |
| [OWN-06](relay-request-sharing.md) | Relay-owned grouping and covering reuse | closed; timing, actual narrow history, independent identity, terminal behavior and replacement wire proof. |
| [OWN-07](routing-filter-fragments.md) | Streamed author fragments and retained fallback | closed; exact public-Fava wire trace plus full routing/feed E2E. |
| [OWN-08](shutdown-resource-release.md) | Completion acknowledges resource release | closed; actual held jobs/destructors and immediate real-Redb reopen with final views retained. |
| [OWN-09](connection-authentication-state.md) | Connection-owned AUTH | closed; stale/resumption cases and actual pooled default-decline interaction; opaque consent isolated. |
| [OWN-10](publication-demand-withdrawal.md) | Reconcile disappearing send demand | closed; actual store failure, ACK/release race, outcome retention and same-socket neighbor progress. |
| [OWN-11](publication-uncertainty-authority.md) | Assembly turns uncertainty into a durable ending | open; inherited source-confirmed mapping, explicit Publications-policy decision required. |

## Completed implementation sequence

1. Completed: establish sound local transitions with OWN-01 and OWN-02 so
   moving notifications out of locks does not introduce stale state publication.
2. Implement one compatible connection owner: OWN-05 and OWN-09. Generic demand
   initiates connection immediately, independent of REQ scheduling. Preserve
   custom authentication isolation and honest event-ID-only send correlation.
3. Implement pending grouping and active coverage in Relays: OWN-06. Original
   deadlines, unchanged sent filters and independent release are required.
4. Carry per-author fragments into additive, generation-safe acquisition:
   OWN-04 and OWN-07. Reduce the bundled private `Node`; retain logical evaluation
   and one executor, not wire identity in the query layer.
5. Run OWN-10 independently in assembly: current demand must withdraw active
   work as well as start it. Separately address repeated Redb full reads/payload
   copies under Events ownership, tracked in milestone 5 of the same plan.
6. Apply OWN-08 throughout those changes. Define shutdown completion early;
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
- Publication cancellation policy and arbitrary overlapping-filter optimization
  remain separate design decisions. Pending author union and active author-set
  coverage are settled requirements, not optional future optimizations.

## Original audit verification limits

This pass reread the named source paths. It did not rerun the workspace or E2E
suites. The earlier public-API reentrancy probe is described in OWN-01; a fresh
attempt on this pass failed before executing the probe because cached `cc`
dependency source files were missing. Historical spike results are explicitly
distinguished from the current lifecycle proof. No implementation fix is
included in this inventory.
