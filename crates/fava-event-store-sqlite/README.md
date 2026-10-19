# fava-event-store-sqlite

SQLite storage for full event records and explicitly supplied relationship facts.
Construct `SqliteStoreBackend::open(path)` and wrap it in `fava_event_store::EventStore`.

`write(records, facts)` merges same-ID signatures and monotonic relay facts. Coordinate and
deletion facts come from the supplied facts; writing a historical body does not select it as the
winner. `read` matches records without applying per-filter limits. `read_facts` supplies named
bodies and relay facts, deletion facts and requested coordinate winners.

Record removal preserves supplied causal facts. Physical retention belongs to this backend;
supersession does not itself erase a named historical body or promise permanent history. This
backend carries no ephemeral-specific code: `fava_event_store::EventStore::write` drops an
ephemeral record before it ever reaches a backend.

Clones share the connection. Backend operations return `SqliteStoreError`;
the surrounding EventStore runtime exposes failures through its counters.

```rust
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::Filter;

let cache = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
assert!(cache.read(&[Filter::new()]).records.is_empty());
```
