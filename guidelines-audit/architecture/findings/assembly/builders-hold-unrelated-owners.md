---
audit_concern: Responsibility
audit_crates: ["fava"]
audit_subsystem: "App Assembly & Bindings"
audit_violation: srp
audit_summary: "Read and publication builders retain unrelated owners, and a feed can keep publication delivery alive."
audit_severity: High
---

# A publication builder holds the reading owners

Both builders retain an `Ops` bundle with the observation, subscription, and publication owners. A
feed keeps the publication owner alive through its subscription description, even though paging only
reads.

Give each builder the owners it calls and keep the shared session as a late-bound input. The strong
outbox-to-`fava` cycle is a separate ownership problem.

[Common bundle](../../../../crates/fava/src/lib.rs#L62-L69) ·
[Cloning the owners](../../../../crates/fava/src/lib.rs#L307-L314) ·
[Publish start](../../../../crates/fava/src/lib.rs#L581-L590) ·
[Subscribe start](../../../../crates/fava/src/lib.rs#L873-L889) ·
[Subscription demand](../../../../crates/fava/src/lib.rs#L981-L994) ·
[Builder lifetime design](../../../../docs/specs/scope.md#L1076-L1081) ·
[Outbox lifetime finding](../../../connections-and-delivery/outbox-keeps-fava-alive.md)
