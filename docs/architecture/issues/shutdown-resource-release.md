# OWN-08: shutdown does not acknowledge completion and resource release

Status: closed in `04df027`, with independent real-Redb immediate-reopen,
held-job/destructor, admission and retained-view proof plus stable integrated
gates. See [final evidence](../resource-demand-plan.md#final-integrated-acceptance).
Baseline and candidate checkpoints below are historical.

Contract: [sharing and lifetime constraints](../resource-demand.md#sharing-and-lifetime-constraints).

## Baseline flow and evidence

This section describes `bdc0d1e`, before the current owner-lifetime work.

[Fava::shutdown](../../../crates/fava/src/lib.rs#L305) signals the delivery
attachment and calls `Relays::shutdown`. It returns synchronously. It does not
await attachment tasks or expose a whole-assembly resource-release completion.
`Fava::drop` makes the same cancellation requests.

The [delivery attachment](../../../crates/fava/src/lib.rs#L311) spawns an outer
observer and per-send tasks that retain owner clones. Shutdown is an input they
must observe; their termination is not joined at the public shutdown boundary.

[Relays::shutdown](../../../crates/fava-relays/src/autonomous.rs#L659) delegates
to its [Owner](../../../crates/fava-relays/src/autonomous.rs#L700), which marks
shutdown and stops live operation controls. It does not await every I/O task's
termination and release of its retained dependencies.

This is not absence of cancellation. It is absence of a completion contract
that establishes when the requested closure has actually released resources.

## Observed consequence and limits

The [current app-construction report](../../../spikes/app-construction/REPORT.md#lifecycle-remains-separate-and-unproved)
states that its final four-test result does not test reopening. It preserves
the earlier immediate-reopen failure, `Database already open. Cannot acquire
lock.`, and the earlier yield-based workaround. That workaround is expressly
not evidence of a reopen-ready guarantee.

This documentation pass did not repeat the Redb reopen experiment. It also
does not claim that shutdown can close a backend while the application still
intentionally owns an independent backend or owner clone.

## Responsibility correction

Each owner must distinguish ending admission, withdrawing execution demand,
and finishing resource release. Assembly composes those existing lifetimes;
it must not assume that sending cancellation means all owners are finished.

Specify whether an operation requests shutdown or acknowledges its completion,
and what retained handles may keep alive afterward. Final observation should
not silently retain a closed execution graph when the API promises release.
An independently retained owner has a different contract from an immutable
final snapshot; the two must not be conflated.

Durable publication intent also differs from active execution. Shutting down
the process need not abandon persisted delivery obligations, while its active
relay claims and background ownership must still be released as promised.

Apply this contract during each resource migration; do not defer task ownership
until an end-stage cleanup. Pending groups, connect/backoff, acceptance, admitted
REQ writes and ordered CLOSE all need a bounded release path. No stale completion
may restore a claim. Final cleanup can temporarily retain the connection but may
not authorize new acquisition. The composed proof is
[milestone 6](../resource-demand-plan.md#milestone-ladder).

## Selected public and private boundary

One verb per owner:
`shutdown(&self) -> impl Future<Output = ()> + Send + 'static`.
Calling stops admission synchronously; awaiting proves owned work and its
destructors have finished. It does not borrow the caller. Fava composes child
owners, its attachment and actual blocking acceptance/signing jobs. Canceling
their async wrappers is insufficient. Preserve Failed facts and durable intent.

Private task tracking must register against the owner's admission-stop gate;
closing a tracker alone does not prevent a late spawn. Foreign callbacks,
notifications and resource drops run outside transition locks. Replaced waits
retire rather than linger until old deadlines. Transport completion follows
destruction of the underlying sink/stream.

Drop retained owner handles, await completion, then reopen. Immutable final
snapshots and result payloads must remain readable without retaining the backend;
independent Events/Publications/Publication/store owners can still hold its lock.
The composed real-Redb witness must demonstrate both cases without sleeps/yields.
The candidate implements these boundaries; focused evidence follows. This is not
whole-foundation closure while Subscriptions admission work remains open.

## Candidate and focused proof

External public-Fava tests hold real AUTH signing and Redb acceptance jobs, then
verify shutdown cannot finish early. With closed query/relay views and immutable
values still held, both Redb files reopen immediately after completion and final
independent-owner drop, with no intervening await. A retained Publication keeps
both locks until dropped, as documented. Durable waiting delivery and cached
events survive; late signing cannot alter a closed owner or erase Failed facts.

Expiry and signing destruction checks use nonblocking witnesses at the promised
boundary. Exported shutdown futures cross real crate boundaries and permit
dropping the caller before awaiting; precise Rust 2024 lifetime capture is tested.
Source peer review and an independent 9-test lifecycle rerun pass. Exact 82-test,
Clippy, docs and seven-target uncached Bazel evidence is in the
[plan](../resource-demand-plan.md#composed-release-focused-candidate-proof).

## Closure criteria

- A public completion boundary proves the documented tasks have terminated
  and their resource claims/dependencies are released.
- With no independent external backend owners, real Redb databases can reopen
  immediately after the promised release boundary, without yield/sleep/polling.
- Retained final snapshots remain readable without silently preventing that
  promised release. Any stronger retained-handle behavior is explicit and tested.
- In-flight signing, acceptance, routing, reads, and sends have defined shutdown
  behavior; late results cannot resurrect closed execution.
- Pending publication intent survives shutdown/reopen according to its durable
  contract; shutdown does not fabricate accepted delivery or abandonment.
- Repeated shutdown is safe, and admission after closure has a defined result.
- Final release during pending grouping, connect/backoff and admitted write is
  covered. A queued REQ cannot appear after its CLOSE; final zero-demand retry
  and I/O tasks end, without disrupting another still-retained resource.

Do not close this issue merely because a cancellation flag is visible or one
task dropped. The acceptance boundary is the resource release promised to the
caller, tested across the composed owner graph.
