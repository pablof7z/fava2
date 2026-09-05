## Context

See proposal.md — Why. Three facts shape the approach.

**The work is already underway and uncommitted.** The Mosaico worktree sits at `e397bbc0` with roughly 200 modified or deleted files. `Cargo.toml` already points at `../fava2/crates/*`, but every retired name is still tracked: `AppRelayRouter` (8 hits), `indexerRelay`/`indexer_relay` (42), `Observation` (49), `SubEffect` (48), `ObservedViews` (29), `RowTransition` (26), `SubscriptionQuery` (19), `RecentRows` (15), `observe_sync` (5), `all_terminal` (3), `.settled(` (3). This is a partially executed cutover, not a green field, and two earlier attempts are parked at `mosaico-cargo-local-cutover-aborted` and `mosaico-tmp-cutover-aborted`.

**Mosaico already has the gate.** `scripts/check_fava_only_vocabulary.sh` rejects the legacy package names, `PlainRelay`, `views_handle`, `ObservedViews`, `SubscriptionQuery`, `observe_sync`, `all_terminal(`, `.settled(` and absolute path dependencies. `justfile` already carries `fmt-check`, `lint`, `loc-check`, `vocabulary-check`, `test-unit`, `test-hermetic-integration`, `test-local-relay`, `test-behavior-contracts`. The gate exists; it does not yet cover the router, indexer and remaining bridge names, and it does not currently pass.

**Fava2 has no git remote.** The plan's "one pinned Fava2 commit through a single Cargo dependency source" has nothing to pin against. The decision recorded on 2026-09-05 is to keep the relative path and carry the obligation forward.

The controlling constraint from the pad is that a slice which replaces a path deletes that path and its dedicated tests in the same change. There is no compatibility facade, dual write or shadow observation step to hide behind, which rules out an incremental strangler and forces the ordering below.

## Goals / Non-Goals

**Goals:**

- One coherent commit sequence over the existing dirty Mosaico worktree, where each commit leaves `cargo check --locked --all-targets` passing.
- The vocabulary gate becomes the mechanical definition of "the bridge is gone", extended to every retired name before the deletions land.
- Product readers change shape exactly once, from drained snapshots to retained handles.

**Non-Goals:**

- Restarting the cutover from `e397bbc0`. The dirty worktree is the starting point; the two aborted attempts are reference material, not branches to resume.
- Reconciling the Slice 2–5 OpenSpec evidence record, which is separate work.
- Any change to Fava2 owner behavior. If a gate cannot be met without one, that is a Fava2 defect to raise, not something to work around in Mosaico.

## Decisions

**Configuration first, then assembly, then readers, then deletions.** The singular `relay` field is the smallest change that nothing else depends on, and it must precede assembly because assembly reads it. Assembly must precede reader replacement because retained handles come from the assembled engine. Deletion comes last because the gate that proves deletion can only pass once nothing calls the deleted code. The alternative — deleting the bridge first to force compiler errors as a worklist — was rejected: it leaves the tree uncompilable across many commits, and a broken `cargo check` removes the only continuous signal that the replacement is faithful.

**Extend the vocabulary gate before deleting, not after.** Add `AppRelayRouter`, `indexerRelay`, `indexer_relay`, `RowTransition`, `RecentRows`, `SubEffect` and `Observation` to `check_fava_only_vocabulary.sh` as the first step of the deletion phase, with the gate expected to fail. The gate's own failure output then enumerates the remaining work and its passing is the completion proof. Adding the names afterward would make the gate a rubber stamp on whatever happened to be deleted.

**`Observation` needs a narrower pattern than the other names.** Forty-nine hits is too many to assume they are all the retired bridge type; ordinary English and unrelated identifiers will collide. Match the retired type and its methods specifically rather than the bare word, and confirm the hit set is the bridge before turning the pattern on.

**Retained handles are held by `FavaHost`; readers borrow them.** `FavaHost` keeps assembly and lifecycle and owns the handle set; product readers take a handle and read its complete current snapshot per request. The alternative — each reader opening its own subscription — was rejected because equal queries would still share an engine node but the product would lose one place to reason about which handles exist, and handle lifetime would follow request lifetime rather than daemon lifetime.

**The demux worker rereads snapshots and decides one-time effects from durable claims.** Mosaico's existing arrival sequence and inbox claims already provide exactly-once semantics across restart. Keeping them means the demux never needs a diff between notifications, which is what makes it safe for it to be woken by a wake-only signal. The alternative — deriving effects from change descriptions — was rejected because it reintroduces a second owner of relay truth.

**Acknowledgement RPCs read the owner condition before terminality.** A failed Publications owner never reaches terminality, so an RPC that waits on terminality alone hangs forever. Reading the condition first converts the storage failure into a returned error. This ordering is a correctness requirement, not an optimization.

**The daemon exits on `PublicationsCondition::Failed` rather than degrading.** A failed owner has frozen its committed facts and withdrawn its effects; there is no in-place repair. Exiting with the exact storage error makes reconstruction the operator's recovery path and keeps the failure legible. The alternative — running read-only — was rejected because it hides an unrecoverable write path behind a partly working daemon.

**Group semantics move wholesale to `fava-simple-groups`; codecs stay.** The dividing line is protocol versus product: NIP-29 identity, queries, state projection and management construction are protocol and move; profile, status, chat, reaction, attachment and lifecycle decoding are product and stay. Mosaico's current special kind-9007 subgroup construction is dropped in favor of the settled kind-9002 parent/child shape rather than ported.

## Risks / Trade-offs

- **The dirty worktree contains an unknown mix of finished and abandoned work.** → Before any new edit, triage the 200 files into keep, redo and revert, and commit the "keep" set on its own so later commits have a clean base. Do not treat a modified file as evidence that its change is correct.
- **`docs/architecture/mvp-plan.md` in Fava2 describes this cutover in the past tense** ("the observation bridge and relay-derived SQLite mirrors are gone"), which the grep counts contradict. → Treat the pad, not that document, as the source of truth, and correct the document's tense when the slice actually completes.
- **Two aborted cutover worktrees exist.** → Read what they hit before repeating it; whatever stopped them is unrecorded and is the most likely thing to stop a third attempt.
- **The pinned-source obligation is knowingly unmet.** → Record it explicitly in the evidence rather than letting a green gate run imply full compliance. A future reader must not mistake this slice for a complete one.
- **`just loc-check` may fail purely from the churn.** → Deletions land in the same commits as their replacements, so the line count should fall rather than rise; if it does not, that is a signal the old path was not actually removed.
- **The daemon failure fixture needs an injectable store failure.** → Drive it through the Publications store boundary with an isolated redb file rather than corrupting a real one, so the test is repeatable and proves termination rather than a crash.

## Migration Plan

`state.db` needs no relay-data migration; schema 25 already excludes relay-derived rows. Operators run `mosaico setup --relay` once, before the new daemon starts, to rewrite `relays` plus `indexerRelay` into the singular field; runtime parsing then accepts only the new field. Fava2 opens a fresh `publications.redb` and never touches the old `fava.redb`, so any legacy publication obligations must be settled or deliberately abandoned before cutover.

Rollback before the first accepted Publication is restoring the old binary, old configuration and archived old store. After the first acceptance there is no automated downgrade: the old binary cannot see Fava2's durable obligations. Keep the old store and exact old binary until the acceptance run and one restart cycle pass, then archive them deliberately.

## Open Questions

- Whether `just loc-check`'s existing `scripts/loc_violations.txt` allowlist needs entries removed once the bridge modules are deleted. Answerable when the deletions land; it changes no requirement and no task boundary.
