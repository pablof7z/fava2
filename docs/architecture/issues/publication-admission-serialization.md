# OWN-02: publication admission unlocks before installing committed state

Status: closed. commit, installation and failure freeze are serialized.
`7d2b51d` adds controlled successful-admission and admission-versus-delivery
regressions, asserting exact current and reconstructed durable identities and
Accepted delivery. parent ordinary workspace checks and 35/35 uncached Bazel
targets passed. the flow below records the original defect.

## controlled before proof

one `cfg(test)` pause sits after a successful admission commit and before state
installation. in corrected code serialization remains held. identical tests on
the preserved historical Publications source let a competing public call finish
while that first admission is still paused; both fail the ownership witness.
these are actual test failures, not compilation failures or native timeouts.
the downstream identity assertions are not reached on that before version.

`4368393` on `proof/own02-before` preserves the source and exact reproduction
command. independent comparison confirmed unchanged historical production code
plus identical test instrumentation, using current build/test infrastructure.
this is not a claim to reproduce the entire historical working tree.

the earlier freeze regression and its observed before failure remain valid;
its large-payload scheduling limitation is not reclassified as deterministic
entry proof. aborted admission, reentrant observation and failure freeze retain
their existing ordinary coverage.

Contract: [state, signals, and effects](../resource-demand.md#state-signals-and-effects).

## Current flow and original evidence

In current `fava-publications`, [Publications::publish](../../../crates/fava-publications/src/lib.rs#L1196):

1. Locks `Inner.transition` and checks the owner condition.
2. Clones `Inner.state` and derives a replacement `PublicationStoreState`.
3. Commits that replacement to `PublicationStore`.
4. While still holding the guard, installs `next` into `Inner.state`, or marks
   the owner failed for an indeterminate commit.
5. [Drops the transition guard](../../../crates/fava-publications/src/lib.rs#L1294).
6. Only afterward wakes observers and installs routed relay work.

Other transitions, including [record_relay_outcome](../../../crates/fava-publications/src/lib.rs#L1363),
take that same guard and derive their replacement from `Inner.state`. Keeping
the guard through local installation prevents them from deriving from stale
state.

## Permitted interleaving

```text
In the former ordering, A commits state S+A to the store, then unlocks
B acquires the lock and reads the still-old in-memory state S
B derives and commits S+B
A and B install their independently derived replacement states
```

Neither replacement necessarily includes both transitions. Depending on the
installation order, the memory level may also disagree with the last durable
commit. This follows from the source ordering; it is not a claim that a
production run or current test has already exhibited lost publications.

The indeterminate branch has a related gap: after the uncertain commit returns,
another transition can enter before `fail` prevents further admission.

## Responsibility correction

Publications owns both durable intent and the authoritative in-memory level
used to derive the next transition. Successful commit and installation of that
level must remain serialized with competing transitions. An indeterminate
result must freeze admission within the same boundary.

Waking observers and installing route execution belong outside that lock.
Separate those effects from local installation rather than moving the whole
transition after unlocking. This must also satisfy
[OWN-01](owner-notification-reentrancy.md).

## Closure criteria

- A controlled concurrent-admission regression proves that both admitted
  publications survive in the current level and persisted state.
- Concurrent admission and delivery progress preserve each other's changes.
- A competing admission cannot proceed after an indeterminate commit has
  established the need to freeze the owner.
- Aborted admission creates no committed publication or send demand.
- Commit order cannot regress the exposed state; observers may reenter safely.
- Tests use ordering witnesses and the real owner API, not timing-based load
  tests alone. Document any internal scheduling seam needed to force the gap.

## Preserve

[Publications::ensure_sends](../../../crates/fava-publications/src/lib.rs#L1442)
installs demand only for an accepted ID whose retained event has that exact ID,
and only for retained destinations that do not yet have relay answers. This
issue does not show the normal delivery attachment sending an uncommitted
candidate. Preserve that committed-demand boundary rather than adding a second
publication authority in assembly or Relays.
