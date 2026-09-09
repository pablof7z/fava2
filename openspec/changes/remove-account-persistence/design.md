## Context

See `proposal.md` for motivation. `fava-accounts` currently carries `session_payload` through its account state, snapshots, constructors, and mutators. `fava-accounts-redb` separately stores `PublicKey -> [u8]`, but it does not store the complete account set, current selection, or signers, and no production code consumes it.

The live `Accounts` owner is still required by Publications, Subscriptions, relay authentication, and the Fava facade. The persistence concern can be removed without changing that owner.

## Goals / Non-Goals

**Goals:**

- Make account state strictly process-lifetime state owned by Fava.
- Leave durable account and signer representation entirely to applications.
- Preserve current account snapshots, notifications, selection, signer attachment, availability, and signing behavior.
- Delete concepts rather than replace the redb crate with another abstraction.

**Non-Goals:**

- Define an application account schema.
- Serialize or reconstruct signer implementations.
- Add bulk import/export operations.
- Preserve compatibility with the removed payload API or redb layout.
- Repackage the live `fava-accounts` owner.

## Decisions

### Delete the storage path without replacement

Remove `fava-accounts-redb` and add no account storage trait. The app already must choose security, migration, and signer restoration. A Fava trait would keep the wrong ownership while merely swapping redb for another backend.

Alternative considered: retain a generic `AccountStore`. Rejected because Fava has no complete durable account value to give it and should not define one.

### Remove opaque bytes from Accounts

Delete the payload field, accessors, constructors, and mutators. Accounts cannot interpret these bytes, and retaining them creates a second mutable copy that callers must synchronize with their own storage.

Alternative considered: retain bytes in memory but remove redb. Rejected because the ownership leak remains even without the backend.

### Preserve explicit reconstruction primitives

Applications reconstruct with the existing `add_account`, `select_account`, and `add_signer` operations. They save whatever they need by reading the existing complete snapshot. No bulk restore operation is added.

Alternative considered: add import/export methods around a Fava-owned serializable account value. Rejected because it would define an unnecessary wire format and pull signer policy back into Fava.

### Keep the live Accounts owner

`fava-accounts` remains the sole live owner of known keys, selection, signer attachment, signer availability, and signing. Removing physical storage does not make those runtime responsibilities app-owned.

Alternative considered: let each app supply account operations directly to Publications and authentication. Rejected because it would create multiple doors to signing and selection and would remove the complete revisioned level observed by other Fava owners.

## Risks / Trade-offs

- [Existing consumers of payload APIs stop compiling] → This is an intentional clean break; remove the APIs without aliases and document app-owned reconstruction.
- [Documentation or tests continue implying Fava persistence] → Search the complete repository for the crate name and every removed identifier, then update all matches.
- [The event-store redb integration test loses account restoration coverage] → Remove only the unrelated account-payload portion; retain event-store durability coverage.
- [An app wants durable login semantics] → The app persists its chosen account record as part of its own login operation before presenting success; Fava does not claim durability.

## Migration Plan

1. Remove opaque payload state and methods from `fava-accounts`; make `add_account` perform direct insertion.
2. Delete `fava-accounts-redb` and remove every workspace, dependency, Bazel, documentation, and test reference.
3. Update architecture and crate documentation to state that apps reconstruct accounts explicitly.
4. Run formatting, workspace tests, Bazel tests, strict OpenSpec validation, and a repository search proving the removed names are absent.

Rollback is source reversion only. No database migration or compatibility reader is retained.
