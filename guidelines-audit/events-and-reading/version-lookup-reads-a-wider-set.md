---
audit_concern: Unnecessary work
---

# A lookup for one event address loads other addresses

When a pending version stops, `fava-event-store` reads all events of the same author and kind,
then discards the other addresses in memory. That produces the right address but can load far
more records. Measure the stop path and narrow the stored read if it can use the same matching
semantics. Impact remains unmeasured.

[Restoration path](../../crates/fava-events/src/lib.rs#L313) ·
[Version lookup](../../crates/fava-event-store/src/lib.rs#L499) ·
[Targeted store design](../../docs/specs/event-store.md#L1326)
