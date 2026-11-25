---
audit_concern: Verification
audit_crates: []
audit_subsystem: "Showcase · Warm Scroll Fixture"
audit_violation: verification-gap
audit_summary: "The warm scroll test relies on another test's process memory and skips when run independently."
audit_severity: Low
---

# The warm scroll test depends on another test's process memory

The cold scroll test stores its directory in XCTest process memory. The warm case skips in a fresh
runner and can reuse a directory even if the cold run failed to reach its row target.

Give warm setup a known populated directory or the result of a successful cold setup. Keep both
cases independently selectable.

[Cold and warm test entry points](../../../../examples/fava-showcase/ios/UITests/ScrollUITests.swift#L111-L126) ·
[Paging shortfall handling](../../../../examples/fava-showcase/ios/UITests/ScrollUITests.swift#L50-L77) ·
[Documented warm run](../../../../docs/specs/swift-bindings.md#L1263-L1282)
