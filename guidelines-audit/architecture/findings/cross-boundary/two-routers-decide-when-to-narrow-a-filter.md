---
audit_concern: Duplicated policy
audit_crates: ["fava-router-fallback", "fava-router-outbox"]
audit_subsystem: "Read Filter Narrowing"
audit_violation: duplicated-policy
audit_summary: "Fallback and outbox separately decide when a read filter can be narrowed."
audit_severity: Medium
---

# Two routing providers decide when a read filter can be narrowed

`fava-router-fallback` and `fava-router-outbox` each send the whole author filter when it has a
limit and narrow it to their chosen authors otherwise. This can drift even though each router should
still choose its own destinations.

Share the filter-shaping decision when changing coverage. Preserve `fava-router-outbox`'s
distinction between authors and `#p` values, and keep relay wire coverage separate.

[Fallback](../../../../crates/routers/fallback/src/lib.rs#L106-L122) ·
[Outbox](../../../../crates/routers/outbox/src/lib.rs#L511-L537) ·
[Outbox filter shaping](../../../../crates/routers/outbox/src/lib.rs#L632-L646) ·
[Outbox design](../../../../docs/specs/routing.md#L857-L869) ·
[Fallback design](../../../../docs/specs/routing.md#L895-L897) ·
[Existing fallback coverage finding](../../../connections-and-delivery/fallback-loses-filters.md) ·
[Relay wire coverage](../../../../crates/fava-relay/src/cover.rs#L113-L135)
