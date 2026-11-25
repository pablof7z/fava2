---
audit_concern: Verification
audit_crates: ["fava-groups-native", "fava"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: verification-gap
audit_summary: "Group opening reported a priority inversion in simulator runs without isolating the wait that caused it."
audit_severity: Low
---

# Opening a group showed a wait in passing simulator tests

Three passing simulator tests reported a priority inversion when opening a group. `Fava::new`
waits synchronously for restored events and is one candidate. The warning did not identify the
cause or measure device impact. Capture the wait before changing app or library setup.

[Recorded warning](../../docs/measurements/nip29-iphone-proof.md#L65) ·
[The app's opening action](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L62) ·
[Storage and library setup](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L88) ·
[Startup waits for event restoration](../../crates/fava/src/lib.rs#L178)
