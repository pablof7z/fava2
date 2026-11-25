---
audit_concern: Contract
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
