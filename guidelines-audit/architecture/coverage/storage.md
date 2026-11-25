# Event acceptance and storage

## Ownership

- `fava-events` verifies received events, resolves changes, and handles replacement, deletion, and expiry. `fava-event-model` holds shared event records and comparison rules. [Event worker](../../../crates/fava-events/src/lib.rs) · [Model](../../../crates/fava-event-model/src/lib.rs)
- `fava-event-store` exposes pending changes alongside physical storage. `fava-observations` owns live selection. Both stored and live reads need the same relay admission rule. [Logical store](../../../crates/fava-event-store/src/lib.rs) · [Shared predicate](../findings/storage/stored-and-live-reads-repeat-relay-admission.md)
- `fava-event-store-memory` and `fava-event-store-sqlite` implement physical retention and retrieval under the shared store contract. [Memory backend](../../../crates/event-store/memory/src/lib.rs) · [SQLite backend](../../../crates/event-store/sqlite/src/lib.rs) · [Split limit](../findings/storage/sqlite-filter-splitting-multiplies-the-limit.md)

## Design issues

- Stored and live reads duplicate the relay admission rule. The physical stores and pending cache derive deletion targets separately. [Relay admission](../findings/storage/stored-and-live-reads-repeat-relay-admission.md) · [Deletion logic](../../events-and-reading/deletion-rules-travel-with-the-raw-event.md)
- Related issues include [different tie-breakers](../../events-and-reading/cache-backends-disagree-about-equal-times.md), [invisible storage failures](../../events-and-reading/cache-failures-are-invisible.md), and [wide version lookup](../../events-and-reading/version-lookup-reads-a-wider-set.md).

[Event and storage findings](../findings/storage/README.md)
