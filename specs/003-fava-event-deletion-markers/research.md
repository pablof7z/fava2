# Deletion marker design decisions

## Keep one resolved write

**Decision.** Add `mark_deleted: Vec<DeletionTarget>` to `EventChange`. Move the existing
`deletion_targets` parser into `fava-events` and keep the shared value type in `fava-event-model`.

**Rationale.** The worker needs the same targets for current removals and late-arrival markers.
The absence of a held row can leave only a marker. The pending overlay currently reads deletion
tags during insertion and completion, and each backend reads them again when writing.
[Worker](../../crates/fava-events/src/lib.rs#L271) · [Pending state](../../crates/fava-event-store/src/lib.rs#L110) ·
[`fava-event-store-memory`](../../crates/event-store/memory/src/lib.rs#L69) ·
[`fava-event-store-sqlite`](../../crates/event-store/sqlite/src/lib.rs#L190)

**Alternatives considered.** A separate write message would reopen the rejected split between
`CacheWrite` and `EventChange`. Moving `DeletionTarget` into `fava-events` would make storage
depend on its caller for the shared value. Keeping the parser public would leave deletion
interpretation outside its owner when `fava-events` is its sole caller.

## Keep the separate stop operation

**Decision.** Supply `unmark: &[DeletionTarget]` to the existing stop calls. The worker derives
unmarks after finding an unpublished event. Keep the stopped event and restored version
arguments for row removal and conditional pointer restoration.

**Rationale.** Stop and write already run in submission order. The stop operation clears the
exact supplied ID/author marker and clears a coordinate cutoff only if it still matches.
The accepted overlap behavior needs no per-deletion provenance or rescan. [Worker stop](../../crates/fava-events/src/lib.rs#L318) ·
[User-agreed undo](../../docs/specs/events.md#L1177)

**Alternatives considered.** An enum of mark and unmark actions on `EventChange` could encode
both directions, but folding storage stop into the write would also need to encode conditional
pointer restoration. Separately passing the marker slice leaves that operation intact.

## Apply the same values to pending and physical state

**Decision.** Use the supplied marker lists to index pending modifications and retire their
entries by submission sequence. Use those lists in the memory lock and SQLite transaction.
Keep SQLite's exact-deletion index updates after commit.

**Rationale.** A pending unmark must mask a persisted mark immediately. A later pending write
must survive completion of an earlier write for the same key. The existing queue retires pending
work after a backend attempt, including an error. This design keeps that behavior and introduces
no retry or durability promise. The empty-write check must count markers so an instruction can
apply with no event or row removals. [Queue and completion](../../crates/fava-event-store/src/lib.rs#L220) ·
[Write submission](../../crates/fava-event-store/src/lib.rs#L555)

**Alternatives considered.** Reparsing for pending completion duplicates policy. Separate
marker jobs would split one accepted write and change when its effects appear.
