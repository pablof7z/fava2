---
audit_concern: Documentation
audit_crates: ["fava-relay", "fava"]
audit_subsystem: "Relay Authentication"
audit_violation: documentation-drift
audit_summary: "The docs describe an authentication policy that the public setup and relay decoder do not implement."
audit_severity: Medium
---

# Relay authentication is described as available

The docs describe an app-selected NIP-42 authentication policy. The decoder drops the challenge
as unsupported and `Fava::new` takes no policy. A relay that requires authentication cannot use
the documented path. Keep the app’s account decision separate from the exchange on the relay
connection when the capability is built.

[Human requirements](../../docs/EXPLICIT_REQUIREMENTS.md#L735) ·
[Current design wording](../../docs/specs/authentication.md#L703) ·
[Open work and stale status](../../docs/specs/authentication.md#L760) ·
[Publication design wording](../../docs/specs/publications.md#L1832) ·
[Decoder](../../crates/fava-relay/src/wire.rs#L144) ·
[Library setup](../../crates/fava/src/lib.rs#L178)
