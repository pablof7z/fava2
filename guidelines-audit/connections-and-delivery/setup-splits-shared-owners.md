---
audit_concern: Responsibility
audit_crates: ["fava", "fava-subscriptions"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: split-state
audit_summary: "Options applied after construction can leave clones using different recent-check memories or encryption stores."
audit_severity: High
---

# One fava can turn into two differently configured handles

Set recent-check capacity or the encryption store after constructing `Fava` and an earlier clone
still uses the previous owner or store. Installed routers may hold such a clone. The built-in
outbox reader currently leaves recent-check skipping off. Set the owners at construction so
every handle sees one configuration.

[fava setup](../../crates/fava/src/lib.rs#L212) ·
[Capacity setting](../../crates/fava/src/lib.rs#L230) ·
[Subscription memory replacement](../../crates/fava-subscriptions/src/lib.rs#L477) ·
[Encryption setting](../../crates/fava/src/lib.rs#L373) ·
[Documented setup order](../../docs/specs/fava.md#L745)
