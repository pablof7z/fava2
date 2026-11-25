---
audit_concern: Responsibility
audit_crates: ["fava-groups-native", "fava-publications"]
audit_subsystem: "Tooling & Examples"
audit_violation: srp
audit_summary: "The iPhone group screen can report relay refusal or waiting without a matching publication outcome."
audit_severity: Medium
---

# The group app can label a stopped post as refusal

The iPhone group app labels a finished post without acceptance “Relay did not accept” and can
say “Waiting for relay” after a signing failure. Ending delivery can also mean stopped before
any reply. Existing tests cover actual refusal, and the sheet has no stop control. Use the
publication state for each label.

[Group publication sheet](../../examples/fava-groups/ios/Sources/GroupScreen.swift#L218) ·
[Definition of ended delivery](../../crates/fava-publications/src/lib.rs#L161) ·
[Signature state](../../crates/fava-publications/src/lib.rs#L253) ·
[Group app setup](../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L88) ·
[Refusal test](../../examples/fava-groups/ios/UITests/FavaGroupsUITests.swift#L71)
