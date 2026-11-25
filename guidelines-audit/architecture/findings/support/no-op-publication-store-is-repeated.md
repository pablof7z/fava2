---
audit_concern: Duplicated policy
audit_crates:
  - event-samples
  - fava-uniffi-bench
  - fava-follows
  - fava-profile
  - fava
audit_subsystem: Discard Store Fixtures
audit_violation: duplicated-policy
audit_summary: "Examples and tests repeat the same publication store that loads nothing and discards saves."
audit_severity: Low
---

# Several helpers repeat the same store that discards publications

`event-samples`, `fava-uniffi-bench`, and tests in `fava-follows`, `fava-profile`, and `fava` each
reuse the same empty-load, discard-save behavior under different store types. The memory adapter
retains records and adds cloning cost.

Share a test-support discard store. Use the memory adapter when a test needs retained records.

[Read tool](../../../../examples/crates/event-samples/src/lib.rs#L459-L473) ·
[Binding benchmark](../../../../crates/fava-uniffi-bench/src/feed_rig.rs#L16-L26) ·
[fava-follows tests](../../../../crates/fava-follows/src/uniffi/tests.rs#L14-L24) ·
[fava-profile tests](../../../../crates/fava-profile/src/live_tests.rs#L13-L23) ·
[fava tests](../../../../crates/fava/tests/close_on_eose.rs#L21-L31) ·
[Memory adapter](../../../../crates/publications-store/memory/src/lib.rs#L23-L41)
