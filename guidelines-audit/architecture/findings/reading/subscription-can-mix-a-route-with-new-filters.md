---
audit_concern: Lifetime and state
---

# A subscription can combine new filters with an old route

When both changes are pending and the route wake wins, `fava-subscriptions` can apply new Bob
filters to explicit relays alongside old Alice demand from the route. The next pass can correct it
after the inconsistent request has reached a relay. No timed transport reproduction was run.

Keep each route alongside the filters that opened it. Apply new filters only with their paired,
watched route.

[Task selection and refresh](../../../../crates/fava-subscriptions/src/lib.rs#L583-L610) ·
[Explicit and routed demand](../../../../crates/fava-subscriptions/src/lib.rs#L629-L653) ·
[Applying request edits](../../../../crates/fava-subscriptions/src/lib.rs#L720-L780) ·
[Responsibility for fixed and live demand](../../../../docs/specs/subscriptions.md#L1488-L1512)
