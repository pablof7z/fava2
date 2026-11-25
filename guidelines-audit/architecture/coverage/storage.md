# Event acceptance and storage

## Findings

- [Event and storage findings](../findings/storage/README.md)
- Earlier findings cover [different tie-breakers](../../events-and-reading/cache-backends-disagree-about-equal-times.md), [invisible storage failures](../../events-and-reading/cache-failures-are-invisible.md), [repeated deletion logic](../../events-and-reading/deletion-rules-travel-with-the-raw-event.md), and [wide version lookup](../../events-and-reading/version-lookup-reads-a-wider-set.md).

## Ownership

- `fava-events` verifies received events, resolves changes, and handles replacement, deletion, and expiry. `fava-event-model` holds shared event records and comparison rules. [Event worker](../../../crates/fava-events/src/lib.rs) · [Model](../../../crates/fava-event-model/src/lib.rs)
- `fava-event-store` exposes pending changes alongside physical storage. `fava-observations` owns live selection. Both stored and live reads need the same relay admission rule. [Logical store](../../../crates/fava-event-store/src/lib.rs) · [Shared predicate](../findings/storage/stored-and-live-reads-repeat-relay-admission.md)
- `fava-event-store-memory` and `fava-event-store-sqlite` implement physical retention and retrieval under the shared store contract. The SQLite split limit is wrong even though the logical store reapplies its own limit. [Memory backend](../../../crates/event-store/memory/src/lib.rs) · [SQLite backend](../../../crates/event-store/sqlite/src/lib.rs) · [Split limit](../findings/storage/sqlite-filter-splitting-multiplies-the-limit.md)

## Verification

Scoped Bazel tests and Swift-enabled Rust builds passed. The SQLite limit issue reproduced through the public store trait. The remaining findings establish source behavior. Lock contention, write saturation, and device behavior remain unmeasured.
