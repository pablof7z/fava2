---
audit_concern: Contract
audit_crates: ["fava-relay", "fava-events"]
audit_subsystem: "Invalid-Event Reporting"
audit_violation: contract-mismatch
audit_summary: "The relay cannot distinguish failed event verification from other drops to count invalid events."
audit_severity: Medium
---

# Apps cannot see a relay's invalid-event total

The requested `invalid_events()` count belongs to each relay across requests and reconnects.
`fava-events` detects bad IDs and signatures, but the relay sees the same empty result for
invalid, deleted, and expired events. Carry an invalid result from the existing verification
step to the originating relay. The handoff is open.

[User decision](../../docs/specs/relays.md#L922) ·
[Relay design and open handoff](../../docs/specs/relays.md#L1735) ·
[Events spec](../../docs/specs/events.md#L1506) ·
[Event input](../../crates/fava-events/src/lib.rs#L120) ·
[Verification outcome](../../crates/fava-events/src/lib.rs#L236)
