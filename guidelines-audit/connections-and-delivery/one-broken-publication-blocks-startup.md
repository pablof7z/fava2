---
audit_concern: Lifetime and state
audit_crates: ["fava-publications-store-json", "fava"]
audit_subsystem: "Publication Recovery"
audit_violation: non-atomic-write
audit_summary: "An interrupted in-place publication write can corrupt a record and prevent library startup."
audit_severity: High
---

# An interrupted save can prevent the whole library from reopening

The JSON publication store overwrites a file in place, then loads all files as one result. An
interrupted overwrite can leave a truncated file that makes `Fava::new` fail even if other records
are intact. The JSON adapter should own atomic replacement. Startup recovery for already-unreadable
files remains open. No disk interruption was reproduced.

[JSON load and save](../../crates/publications-store/json/src/lib.rs#L29) ·
[Library startup](../../crates/fava/src/lib.rs#L178) ·
[Storage decision A17](../../docs/specs/publications.md#L1672)
