---
audit_concern: Documentation
---

# The signer guide still says encryption is missing

The signer spec says content encryption capability checks are absent. The public signer exposes
both capabilities, the local signer supplies them, and `fava` delegates cache misses to the
signer. Update the guide and keep content encryption distinct from private key export.

[Current-status claim](../../docs/specs/signer.md#L465) ·
[Signer capability methods](../../crates/fava-signer/src/lib.rs#L35) ·
[Local signer implementations](../../crates/fava-signer-local/src/lib.rs#L130) ·
[App-facing decrypt](../../crates/fava/src/lib.rs#L381)
