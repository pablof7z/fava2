---
audit_concern: Unnecessary work
audit_crates:
  - fava-publications
  - fava-routing
audit_subsystem: Publication Route Input
audit_violation: unnecessary-work
audit_summary: "Opening a publication route clones the event payload despite an existing immutable snapshot."
audit_severity: Low
---

# Publication routing copies an event already held as an immutable snapshot

`fava-publications` clones its `Arc<Event>` payload when opening a route; `fava-routing` wraps that
copy in another `Arc`. Signing replaces the pointer instead of mutating the earlier event, so
sharing preserves the route's opening snapshot.

Pass the existing shared event through the same route constructor.

[Stored event](../../../../crates/fava-publications/src/lib.rs#L133-L141) ·
[Copy at route opening](../../../../crates/fava-publications/src/lib.rs#L966-L970) ·
[Routing constructor](../../../../crates/fava-routing/src/lib.rs#L11-L31) ·
[Event fields](../../../../crates/fava-primitives/src/lib.rs#L25-L50) ·
[Tag containers](../../../../crates/fava-primitives/src/tag.rs#L96) ·
[List of tags](../../../../crates/fava-primitives/src/tag.rs#L224) ·
[Signing replaces the snapshot](../../../../crates/fava-publications/src/lib.rs#L1112-L1122) ·
[Snapshot rule](../../../../docs/specs/routing.md#L812-L817)
