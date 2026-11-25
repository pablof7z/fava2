---
audit_concern: Verification
audit_crates: ["fava-event-store", "fava-event-store-memory", "fava-event-store-sqlite"]
audit_subsystem: "Backend Contract Tests"
audit_violation: verification-gap
audit_summary: "The shared store conformance suite named in the docs has no runnable target."
audit_severity: Low
---

# The documented shared store check has no runnable target

The documented shared `crates/fava-event-store/tests/conformance.rs` target is missing. SQLite
and the memory backend have their own checks, and some shared cache behavior is tested. State
which storage contract cases actually run against both backends.

[Store test design](../../docs/specs/event-store.md#design) ·
[Verification assumption A12](../../docs/specs/verification.md#assumptions) ·
[Current cache test targets](../../crates/fava-event-store/BUILD.bazel) ·
[Memory backend](../../crates/event-store/memory/src/lib.rs)
