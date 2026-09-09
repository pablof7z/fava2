# OWN-02: publication admission unlocks before installing committed state

Status: open — implementation corrected in `5eb8bfb`; original closure
verification incomplete. commit, installation and failure freeze are serialized.
the passing freeze regression has an observed before/after failure but uses a
large payload to widen the old scheduling window; its rendezvous does not prove
entry into that window. controlled concurrent successful admissions and
admission-versus-delivery preservation remain to be verified. the flow below
records the original defect.

Contract: [state, signals, and effects](../resource-demand.md#state-signals-and-effects).

## Original flow and evidence

In `fava-publications`, [Publications::publish_as](../../../crates/fava-publications/src/lib.rs#L1258):

1. Locks `Inner.transition` and checks the owner condition.
2. Clones `Inner.state` and derives a replacement `PublicationStoreState`.
3. Commits that replacement to `PublicationStore`.
4. [Drops the transition guard](../../../crates/fava-publications/src/lib.rs#L1347).
5. Only afterward installs `next` into `Inner.state`, or marks the owner failed
   for an indeterminate commit.

Other transitions, including [record_delivery](../../../crates/fava-publications/src/lib.rs#L1412),
take that same guard and derive their replacement from `Inner.state`. The guard
therefore stops serializing the admission before its result is locally installed.

## Permitted interleaving

```text
A commits state S+A to the store, then unlocks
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

[PublicationsSnapshot::send_demand](../../../crates/fava-publications/src/lib.rs#L919)
already requires a running owner, accepted materialization, the exact event,
and waiting delivery records. This issue does not show the normal delivery
attachment sending an uncommitted candidate. Preserve that committed-demand
boundary rather than adding a second publication authority in assembly or Relays.
