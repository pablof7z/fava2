---
audit_concern: Duplicated policy
---

# Two router crates implement the same relay list editing procedure

`fava-router-app` and `fava-router-fallback` each lock, copy, conditionally replace, and publish
their relay set. Their destination selection differs. Outbox edits also manage indexer work.

Share a small conditional edit if an existing state primitive fits. Keep destinations and each list
with its own router.

[App relay edits](../../../../crates/routers/app/src/lib.rs#L41-L83) ·
[Fallback relay edits](../../../../crates/routers/fallback/src/lib.rs#L29-L70) ·
[Outbox indexer transitions](../../../../crates/routers/outbox/src/lib.rs#L113-L155) ·
[Shared app-facing rule](../../../../docs/specs/routing.md#L960-L973) ·
[App selection](../../../../crates/routers/app/src/lib.rs#L103-L122) ·
[Fallback selection](../../../../crates/routers/fallback/src/lib.rs#L88-L151)
