---
audit_concern: Verification
audit_crates: ["fava-feed"]
audit_subsystem: "Tooling & Examples"
audit_violation: verification-gap
audit_summary: "The paging test can wait for a request the feed already made automatically."
audit_severity: Low
---

# Feed paging proof depends on timing

At `8779e084` the full Bazel run timed out waiting for a page request. An immediate uncached run
of the feed target passed. The feed can ask another page automatically after no progress, so the
test can start waiting after the call it expects. The actual order was not captured. Control
reply ordering before changing production behavior.

[Feed test and two explicit page requests](../../crates/fava-feed/src/tests.rs#L1163) ·
[Test expectation](../../crates/fava-feed/src/tests.rs#L1205) ·
[Automatic follow-up request](../../crates/fava-feed/src/lib.rs#L1065)
