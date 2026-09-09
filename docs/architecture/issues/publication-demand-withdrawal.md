# OWN-10: delivery attachment admits demand but does not reconcile withdrawal

Status: open; implementation candidate has focused regression evidence, pending
independent review and composed release proof. The failure/withdrawal interleaving
was reproduced before the candidate and passes afterward. This is a lifetime
mismatch at the Publications-to-Relays boundary, independent of pooling.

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

Worker verification on 2026-09-10, based on `1447c6c` plus the candidate and
concurrent shared-connection changes (not a stable whole-workspace gate):

- Before the fix, `tools/cargow test -p fava tests::publication_failure_withdraws_a_held_send_without_stopping_unrelated_read -- --exact --nocapture`
  failed at the physical connection-release witness. Afterward it passes.
- `tools/cargow nextest run -p fava`: 9/9 passed, run
  `fd839094-2e09-4753-a309-6ac7d9fcd085`.
- `tools/cargow clippy -p fava --all-targets --no-deps -- -D warnings`,
  formatting/diff checks and `tools/check-build-parity.sh` passed. Fava has no
  doctests. Full-dependency Clippy was not claimed green during concurrent edits.
- Controlled tests cover withdrawal before held write completion and terminal
  ACK before failed durable recording, including exact rejected-commit identity.

Independent review found a remaining check/drop race: the reconciler snapshots a
nonterminal send, then drops it because demand disappeared. Accepted can install
between that snapshot and release, after which the wake-only observer cannot read
the final fact. Snapshot-before-drop is not an atomic outcome handoff. The candidate
must fix this with non-retaining final-state access or an equivalent atomic release
boundary and prove this exact interleaving before closure.

Also required: deterministic observer/dependency teardown, withdrawal with an
unrelated operation on the same physical connection, and broad stable-source
verification. The current custom-auth fixture deliberately isolates connections;
it is not proof of shared-socket interaction. An ACK arriving after withdrawal is
not claimed to have been observed or retained.
