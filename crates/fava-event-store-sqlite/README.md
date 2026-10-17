# fava-event-store-sqlite

SQLite storage for full event records and explicitly supplied relationship facts.
Construct `SqliteStoreBackend::open(path)` and wrap it in `fava_event_store::EventStore`.

`write(records, support)` merges same-ID signatures and monotonic relay facts. Coordinate and
deletion facts come from the supplied support; writing a historical body does not select it as the
winner. `read` matches records without applying per-filter limits. `read_named` supplies named
bodies and relay facts, deletion facts and requested coordinate winners.

Record removal preserves supplied causal facts. Physical retention belongs to this backend;
supersession does not itself erase a named historical body or promise permanent history.

Ephemeral records use session memory inside this cache rather than SQLite rows. They participate
in the same reads, named lookup, count and removal as other records, and disappear when this
backend session ends. No separate occurrence API exists.

Clones share the connection and session state. Backend operations return `SqliteStoreError`;
the surrounding EventStore runtime exposes failures through its counters.

```rust
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use nostr::prelude::Filter;

let cache = EventStore::new(SqliteStoreBackend::open(":memory:").unwrap());
assert!(cache.read(&[Filter::new()]).records.is_empty());
```
