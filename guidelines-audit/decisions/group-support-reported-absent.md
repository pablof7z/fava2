---
audit_concern: Documentation
audit_crates: ["fava-simple-groups", "fava-repl", "fava-groups-native"]
audit_subsystem: "Group Capability Status"
audit_violation: documentation-drift
audit_summary: "The capability inventory marks group support and examples absent even though the crate and examples exist."
audit_severity: Low
---

# The group feature still appears as unbuilt

The capability inventory says the group library and its examples are absent. `fava-simple-groups`
and terminal showcases exist. The iPhone example read and posted in the simulator against an
enforcing relay. Relay-specific current metadata remains deferred.

[Product list](../../docs/specs/product.md#crates) ·
[Capability inventory](../../docs/notes/wanted-capabilities.md#summary) ·
[Library usage](../../crates/fava-simple-groups/README.md) ·
[iPhone proof and limits](../../docs/measurements/nip29-iphone-proof.md) ·
[Group rules and decisions](../../docs/specs/protocols.md)
