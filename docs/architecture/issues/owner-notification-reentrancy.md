# OWN-01: owner transitions wake observers while locked

Status: closed. the original correction (`5eb8bfb`) and normal regressions now
include Events/Publications failure reentry, distinct Events closure wakes,
signer retirement, and delayed/coalesced notification behavior. routing-policy
retirement (`4b1936a`) and concurrent retained-route retirement (`2a39a75`) were
also reproduced before correction and verified afterward. parent ordinary
workspace checks and 35/35 uncached Bazel targets passed; independent review
checked the full retirement paths. the flow below records the original defect.

## closure boundaries

runtime tests witness direct routing-policy destruction, losing retained-route
registration destruction, preserved route identity and winner-only send demand.
source inspection confirms that the losing branch returns before observation
can start; the no-policy branch creates no route to retire. final-owner teardown
holds no owner transition lock, and async route observers hold a weak owner
reference. this establishes the lock boundary, not completion of asynchronous
resource release: that remains [OWN-08](shutdown-resource-release.md).

the retained-route before proof is preserved in `83e41b8`; Events failure and
closure tests are in `3d23594` and `446086e`. ordinary tests are the maintained
verification path, not the historical private probes described below.

Contract: [state, signals, and effects](../resource-demand.md#state-signals-and-effects).

## Original flow and evidence

- `fava-accounts`: [Accounts::mutate](../../../crates/fava-accounts/src/lib.rs#L432)
  holds `Inner.state` while `commit` calls `Value::set`.
- `fava-events`: [Events::accept](../../../crates/fava-events/src/lib.rs#L837)
  holds `Inner.transition` through the revision notification at line 897.
- `fava-publications`: [record_delivery](../../../crates/fava-publications/src/lib.rs#L1412)
  holds `Inner.transition`; [commit_progress](../../../crates/fava-publications/src/lib.rs#L1794)
  installs state and sends the change notification before that guard is released.
- `fava-live`: [Value::set](../../../crates/fava-live/src/lib.rs#L198)
  correctly releases its own observation locks before notifying. It cannot
  release an enclosing caller's owner lock.

```text
owner transition holds lock
  -> change notification wakes registered Waker synchronously
    -> Waker calls the owner's public mutation API
      -> waits for the lock still held by the notifying transition
```

“Wake-only” describes what an observation communicates. It does not guarantee
that invoking a registered waker merely enqueues work or cannot reenter code.
The owner must not depend on a particular executor's wake implementation.

## Observed failure and reproduction boundary

The earlier private probe polled each owner's actual `changed()` future with a
custom `std::task::Wake`. The waker reported entry over a channel, then invoked
another public mutation. The triggering mutation and reentry were:

| Owner | Trigger | Mutation inside the wake |
| --- | --- | --- |
| Accounts | `add_account` | `clear_current_account` |
| Events | `accept(first_event)` | `accept(second_event)` |
| Publications | `record_delivery` for an accepted local event | `publish` |

All three reported `BLOCKED after synchronous observer reentered owner mutation`.
The probe waited for confirmed wake entry, then bounded the wait for return;
blocked threads were confined to the probe process. It was not a network test
and is not yet a checked-in regression.

A fresh build/run attempt during this pass did not execute: the local Cargo
cache lacked modules under `cc-1.4.5/src/target/` (`apple`, `generated`, `llvm`,
and `parser`). Therefore the runtime result above is the earlier audit result,
not a fresh passing or failing test run.

## Responsibility correction

Each owner must serialize and install its authoritative local state, then
deliver wakes outside its transition locks. Review replaced user-owned values
as well: releasing such values can execute destructors, not just free memory.

State installation and notification must be separable without allowing an
older committed level to replace a newer one. Simply moving the entire
`Value::set` call outside a lock can trade deadlock for reordering; coordinate
this work with [OWN-02](publication-admission-serialization.md).

## Closure criteria

- Bounded public-API tests for all three owners witness reentrant mutation
  returning and the resulting current state, with no sleeps as ordering proof.
- Concurrent transitions cannot publish older snapshots over newer state.
- Coalesced wakes still lead observers to the complete current level.
- Replaced user-owned payloads and closure/failure notifications are checked
  for the same lock boundary; fixing only the reproduced success paths is
  insufficient to establish the owner-wide rule.
- `fava-live` remains consumer-neutral. It must not learn which owner to unlock
  or gain an executor-specific scheduling requirement to hide this issue.
