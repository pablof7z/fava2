---
audit_concern: Responsibility
audit_crates: ["fava-cli"]
audit_subsystem: "Swift Projection Discovery"
audit_violation: duplicated-policy
audit_summary: "The packager guesses projection ownership in two places and can drop the declaring crate's Swift settings."
audit_severity: Medium
---

# The packager can lose a declaring crate's Swift configuration

`fava-cli` guesses the compiled crate name from the Cargo package name and excludes Git and registry
packages from its lookup. A library target can use a different name, causing `uniffi.toml` to be
skipped. Swift companion collection repeats the guess. Current local examples have matching names.

Map linked projection names to declaring Cargo library targets once and use that mapping for both
settings and companions.

[Lookup](../../../../crates/fava-cli/src/swift.rs#L176-L200) ·
[Companion Swift selection](../../../../crates/fava-cli/src/swift.rs#L314-L347) ·
[Bindgen lookup](../../../../third_party/uniffi_bindgen/src/global_config.rs#L97-L118) ·
[Third-party projection decision](../../../../docs/specs/swift-bindings.md#L318-L337)
