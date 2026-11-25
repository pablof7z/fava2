---
audit_concern: Documentation
audit_crates: ["fava-signer", "fava-signer-local", "fava"]
audit_subsystem: "Content Encryption Capabilities"
audit_violation: documentation-drift
audit_summary: "The signer guide reports encryption as absent despite the implemented capabilities and local signer."
audit_severity: Low
---

# The signer guide still says encryption is missing

The signer spec says content encryption capability checks are absent. The public signer exposes
both capabilities, the local signer supplies them, and `fava` delegates cache misses to the
signer. Update the guide and keep content encryption distinct from private key export.

[Current-status claim](../../docs/specs/signer.md#L465) ·
[Signer capability methods](../../crates/fava-signer/src/lib.rs#L35) ·
[Local signer implementations](../../crates/fava-signer-local/src/lib.rs#L130) ·
[App-facing decrypt](../../crates/fava/src/lib.rs#L381)
