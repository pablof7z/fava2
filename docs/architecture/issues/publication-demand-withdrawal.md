# OWN-10: delivery attachment admits demand but does not reconcile withdrawal

Status: original lifetime criteria closed in `04df027`, including withdrawal,
terminal-fact race, independent neighbor progress and composed release. See
[final evidence](../resource-demand-plan.md#final-integrated-acceptance).
The separate inherited outcome-policy issue remains open as
[OWN-11](publication-uncertainty-authority.md). Baseline and candidate checkpoints
below are historical; lifetime closure is not uncertainty-policy closure.

Contract: [publication demand lifetime](../resource-demand.md#example-a-publication-to-relay-a).

## Reviewed baseline flow and evidence

The following describes `bdc0d1e`, before the implementation candidate.

In `fava-publications`, [PublicationsSnapshot::send_demand](../../../crates/fava-publications/src/lib.rs#L919)
returns no demand when the owner is not `Running`. While running, it includes
only accepted candidates with matching waiting deliveries.
[Publications::fail](../../../crates/fava-publications/src/lib.rs#L1815)
changes the owner condition to `Failed` and notifies observers. Failure can
therefore remove the exposed send-demand level while an earlier send is active.

In `fava`, [start_delivery_attachment](../../../crates/fava/src/lib.rs#L311)
reads that level and starts missing operations, keyed by publication and relay.
It does not compare retained operations with absent demands or remove operations
whose requirement disappeared. Its registration map stores `OperationId`, while
the per-send task holds the actual retained `RelaySend` and its live cursor.

Until a terminal relay result, that task watches only relay progress and
assembly shutdown. It begins observing publication changes when trying to
record the terminal result, not while deciding whether the send remains needed.

```text
Publications exposes demand D -> attachment retains send S
Publications becomes Failed -> current send demand becomes empty
attachment sees no new work -> S remains retained by its task
S continues until its own outcome or assembly shutdown
```

The relay API already has [retention-driven cancellation](../../../crates/fava-relays/src/autonomous.rs#L400).
The missing part is withdrawing the attachment's live operation claim when its
authoritative upstream execution requirement is no longer present.

## Why this is architectural

The attachment treats demand as “start this once” rather than a current retained
requirement. Operation lifetime is then controlled by its worker task, without
reconciling the Publications-owned level that originally authorized it.

Owner failure is an existing way for demand to disappear; this concern does
not rely on inventing a user-cancellation API. If a started send is intended to
remain independently authorized after upstream failure, that is a different
lifetime contract and must be represented explicitly. The current empty demand
level does not communicate such a retained claim.

## Responsibility correction

The attachment must reconcile additions and withdrawals through public owner
boundaries. Publications owns which execution requirements remain; Relays owns
how a released operation stops and how its connection claim is released.
Assembly must not infer publication abandonment or imperatively close sockets.

Separate active operation retention from retaining a factual terminal outcome
until Publications records it. Withdrawal cannot undo transmitted bytes or
turn a real acceptance into a refusal. Conversely, retaining an outcome must
not keep pending socket work alive or authorize retransmission.

This is an independently useful parallel slice, not blocked by pooling:
[milestone 4](../resource-demand-plan.md#milestone-ladder). Replace the start-only
attachment with reconciliation of the current admitted demand set. Release a
removed active registration outside transition locks; do not teach Relays to
read Publications internals. Keep a terminal outcome's value separately until
recording is settled, without retaining active socket demand.

## Closure criteria

- A controlled public-API test admits a send, holds its connection/write
  progress, then makes Publications fail through an actual store outcome.
  The now-empty demand level causes the active claim to be withdrawn.
- The test witnesses cancellation/resource release, not merely absence of new
  operation registrations. Bytes already transmitted remain honestly uncertain
  or reported according to the actual relay outcome.
- Withdrawal racing with a terminal result preserves that result's exact
  publication, event, and relay identity without starting replacement work.
- A terminal outcome awaiting durable recording remains inspectable without
  retaining active connection demand.
- Dropping only a publication UI handle does not withdraw durable intent;
  any future explicit cancellation originates in Publications policy.
- Shared-resource implementations release only this claim, leaving unrelated
  operations and their connection requirements intact.

## Candidate and focused evidence

The candidate replaces the start-only ID map and owner-holding send workers with
one attachment reconciler. It retains exact `(publication, relay, event)` claims,
withdraws absent demand, and captures terminal facts separately. Wake-only send
observers do not retain operations. Permanent Publications failure terminates
those observers and releases domain-owner clones instead of retrying forever.

Worker verification on 2026-09-10, with concurrent shared-connection and routing
changes (not a stable whole-workspace gate):

- Before the fix, `tools/cargow test -p fava tests::publication_failure_withdraws_a_held_send_without_stopping_unrelated_read -- --exact --nocapture`
  failed at the physical connection-release witness. Afterward it passes.
- `tools/cargow nextest run -p fava`: 10/10 passed, run
  `23cd34b8-54f1-4c6b-b28b-7b4894ac19a1`.
- `tools/cargow clippy -p fava --all-targets --no-deps -- -D warnings`,
  formatting/diff checks and `tools/check-build-parity.sh` passed. Fava has no
  doctests. Full-dependency Clippy was not claimed green during concurrent edits.
- Uncached Bazel Fava unit/integration targets passed, invocation
  `b0900e13-f65d-4b16-a1d7-70ada963abed`. Fava source stayed stable; Bazel flagged
  concurrent Subscriptions mutation, so this is not stable combined-tree proof.
- Controlled tests cover withdrawal before held write completion, terminal ACK
  before failed durable recording, and the exact snapshot/release race below.

Independent review found a check/drop race: the reconciler snapshots a
nonterminal send, then drops it because demand disappeared. Accepted can install
between that snapshot and release, after which the wake-only observer cannot read
the final fact. The candidate fixes it with `RelaySend::release(self)`, which
withdraws that retained handle and returns non-retaining observation of the same
final-state value. Other retained operation clones still retain their claims.
Attachment keeps active claims, releasing observations and immutable outcomes
separate. Local Released is not recorded as a new durable delivery result.

The exact race failed before the fix: “installed ACK was lost at claim release.”
It now preserves Accepted installed after the nonterminal check but before
release. A neighboring REQ processes EOSE on the same pooled socket afterward;
observer and store-owner drop witnesses complete while immutable facts remain
readable. No claim is made that an ACK arriving only after withdrawal was seen.
Whole-Fava release and broad stable-source verification remain required.

## Separate inherited policy mismatch

Current and baseline assembly both map Unconfirmed relay endings to durable
Stopped. That is separate from withdrawing claims and preserving final facts;
this issue's lifetime fixes do not establish Publications-owned uncertainty or
retry policy. The [milestone plan](../resource-demand-plan.md#separate-publication-outcome-policy-decision)
and Pad record the unresolved decision explicitly. Do not describe current
Unconfirmed delivery as durable Waiting or silently change it during pooling.
