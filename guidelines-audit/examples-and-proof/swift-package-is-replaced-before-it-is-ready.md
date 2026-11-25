---
audit_concern: Lifetime and state
audit_crates: ["fava-cli"]
audit_subsystem: "Swift Package Replacement"
audit_violation: non-atomic-write
audit_summary: "A packaging failure after deleting the existing Swift package can leave the consumer with an incomplete replacement."
audit_severity: Medium
---

# A Swift package rebuild can discard the last usable package

`fava-cli` deletes the current package after building native libraries but before generating
Swift source, bundling Apple libraries, and writing the manifest. A later failure can leave an
incomplete package in place of a usable one. Generate the replacement separately and install it
only after all steps succeed.

[Output and generation order](../../crates/fava-cli/src/swift.rs#L25) ·
[Output contract](../../crates/fava-cli/README.md#L26)
