---
audit_concern: Verification
audit_crates: []
audit_subsystem: "Showcase · Corrupt Key Fixture"
audit_violation: verification-gap
audit_summary: "The corrupt key test writes outside the directory the app reads."
audit_severity: Low
---

# The corrupt key test writes outside the path the app reads

The corrupt-key test writes a relative path from the runner. The app reads that name under its own
Application Support directory. The setup therefore does not establish that the app sees the corrupt
file. No Apple run was made.

Prepare the corrupt fixture in the same app-owned directory used at launch. Preserve the separate
behavior for missing and corrupt keys.

[Test launcher and directory naming](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L11-L20) ·
[Corrupt fixture writer](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L153-L166) ·
[App path and read](../../../../examples/fava-showcase/ios/Sources/ShowcaseApp.swift#L13-L40)
