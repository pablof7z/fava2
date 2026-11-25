---
audit_concern: Responsibility
audit_crates: []
audit_subsystem: "Showcase · Profile Observation Ownership"
audit_violation: srp
audit_summary: "The Showcase profile screen and its name view separately observe the same author."
audit_severity: Medium
---

# The profile screen opens the same author twice

`ProfileScreen` and its `AuthorName` child each start a `fava-profile` subscription for the same
key. Relay sharing can merge requests, but both local observations and projections still run. The
navigation test checks release, not the local count.

Use the screen's existing profile for both fields. Keep `AuthorName`'s independent lookup where list
rows need it.

[Two Swift views and their lookups](../../../../examples/fava-showcase/ios/Sources/Tabs.swift#L121-L154) ·
[Swift lookup](../../../../crates/fava-profile/swift/FavaProfile.swift#L1-L9) ·
[Subscription ownership](../../../../crates/fava-profile/src/lib.rs#L40-L73) ·
[Navigation test](../../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L68-L115)
