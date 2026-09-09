# OWN-03: Publications invokes Events inside its own transition

Status: open. Source-confirmed cross-owner execution coupling; a deadlock
specifically exercising this two-owner path has not been independently
reproduced. Calling a public owner API is legitimate; holding the calling
owner's transition lock across that call is the problem here.

Contract: [state, signals, and effects](../resource-demand.md#state-signals-and-effects).

## Current flow and evidence

In `fava-publications`, [Publications::accept_one](../../../crates/fava-publications/src/lib.rs#L1724)
locks `Inner.transition`, selects an `AwaitingEventAcceptance` candidate, and
calls `self.inner.events.accept(...)` before releasing the guard. It then
updates materialization and commits publication progress under the same guard.

```text
Publications transition lock
  -> Events::accept
    -> Events transition, store work, observer notification
  -> Publications records Accepted or an acceptance failure
```

Events still owns event validation and accepted event truth; Publications does
not directly edit Events' private state. However, its locked transition now
includes the execution and observation behavior of a second owner.

An Events observer that reenters Publications can encounter the Publications
lock held by its caller. Fixing Events' own lock-before-notification ordering
alone does not remove this outer lock. This is why
[OWN-01](owner-notification-reentrancy.md) and this issue are distinct.

## Responsibility correction

Publications should select and retain the exact acceptance work in a local
transition, perform the Events operation outside the Publications transition
lock, then admit the result in a subsequent local transition after checking
that it still belongs to the current publication and candidate.

Events decides acceptance. Publications decides what that acceptance means for
its own materialization and delivery obligations. No distributed transaction
or new event-acceptance authority is required. The existing
[signing path](../../../crates/fava-publications/src/lib.rs#L1583) already has a
select-work / release-lock / complete-work shape worth preserving and comparing.

The handoff must explicitly handle “Events accepted, but the publication
progress commit failed.” Events' accepted truth is not rolled back or replaced
by a fabricated publication success. Reprocessing the exact candidate and
freezing uncertain publication state must follow their respective owner contracts.

## Closure criteria

- An Events observer can read and mutate Publications during acceptance without
  waiting on a Publications transition that invoked it.
- Multiple wakeups do not create conflicting acceptance work for one candidate.
- Acceptance results are checked against publication identity, candidate event
  identity, and the current eligible materialization state before installation.
- Late completion after closure or supersession cannot revive obsolete work.
- A failed publication progress commit after Events acceptance does not expose
  uncommitted send demand or forget Events' actual acceptance.
- The handoff uses existing owners and their public boundaries; neither owner
  receives permission to mutate the other's internal state.
