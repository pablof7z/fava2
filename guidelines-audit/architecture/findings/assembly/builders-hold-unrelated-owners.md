# A publication builder holds the reading owners

**Confirmed from source.** Both builders get the same `Ops` bundle. It clones the observation,
subscription and publication owners. The publish builder calls only the publication owner;
the subscribe builder calls only the observation and subscription owners. Each retains owners
it never uses. For example, a feed may retain a subscription description while paging. That
description also holds the publication owner, although paging never publishes.
[Common bundle](../../../../crates/fava/src/lib.rs#L62-L69) ·
[Cloning the owners](../../../../crates/fava/src/lib.rs#L307-L314) ·
[Publish start](../../../../crates/fava/src/lib.rs#L581-L590) ·
[Subscribe start](../../../../crates/fava/src/lib.rs#L873-L889) ·
[Subscription demand](../../../../crates/fava/src/lib.rs#L981-L994) ·
[Builder lifetime design](../../../../docs/specs/scope.md#L1076-L1081)

**Keep or cut.** Store the owner handles each builder calls and keep the shared session as its
late-bound input. Session resolution needs only that input. This trims lifetime and dependency
edges without changing the fluent settings or splitting the builders' existing entry points.
The strong outbox-to-library cycle is a separate path that still needs its own correction.
[Outbox lifetime finding](../../../connections-and-delivery/outbox-keeps-fava-alive.md)
