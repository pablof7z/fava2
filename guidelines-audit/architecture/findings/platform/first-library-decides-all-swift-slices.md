---
audit_concern: Contract
audit_crates: ["fava-cli"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: contract-mismatch
audit_summary: "The packager uses the first native slice's Swift interface for every target without checking the others."
audit_severity: Medium
---

# The first native library decides the Swift interface for all targets

`fava-cli swift` generates Swift and C declarations from the first native library and uses those
headers for every target. A target-specific projection could leave another slice unable to link, and
reversing targets could change the interface. No mismatch was found in the current examples.

Have the packager verify that all slices expose the same interface before combining them.

[Public target option](../../../../crates/fava-cli/src/main.rs#L24-L35) ·
[First-library selection](../../../../crates/fava-cli/src/swift.rs#L25-L65) ·
[Framework assembly](../../../../crates/fava-cli/src/swift.rs#L255-L277) ·
[Package contract](../../../../crates/fava-cli/README.md#L25-L43)
