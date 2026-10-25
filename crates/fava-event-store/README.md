# fava-event-store

Read-visible Nostr event caching over a supplied physical `StoreBackend`. Callers submit resolved
`EventChange` values; the cache merges copies of an event, retains coordinate and deletion
metadata, and selects query results. Accepted changes are readable before physical persistence.

## Open a cache and write changes

Wrap a backend with `EventStore::new(backend)` to obtain an `EventCache`. Clones share pending
visibility, one physical writer and diagnostics. The backend supplies persistence and retention.

```rust
# use std::sync::Arc;
# use fava_event_model::{EventChange, EventWithRelays};
# use fava_primitives::EventBuilder;
# use fava_event_store::{EventCache, EventStore};
# use fava_event_store_sqlite::SqliteStoreBackend;
# use fava_test_support::TestAccount;
# use nostr::prelude::{Filter, Kind};
let cache = EventStore::new(SqliteStoreBackend::open(":memory:")?);
# let author = TestAccount::new("author").public_key();
# let event = EventBuilder::new(Kind::TextNote, "hello").finalize(author);
let record = EventWithRelays { event: Arc::new(event), relays: Default::default() };
cache.write(&EventChange { event: Some(record.clone()), ..Default::default() });

let found = cache.query(&[Filter::new().id(record.id())]);
assert_eq!(found, vec![record]);
println!("{}: {}", found[0].id(), found[0].event.content);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`write(&EventChange)` stores `change.event`, unions its relays and keeps a known signature.
It sets the coordinate pointer unless the change is `superseded`, records the deletion event's
targets through `deletion_targets`, and hard-deletes `change.deletes`. Relay associations contain
only relays that accepted the event or returned it on a REQ.

Pending events, removals, coordinate state and author-qualified deletion markers are readable
by key. The writer applies changes in submission order; completing an older write preserves newer
pending changes. `EventStore::status()` reports counted read and write failures.

The logical write boundary skips ephemeral events before enqueueing them. The rest of the change
still applies.

## Query events

`query(filters)` returns `Vec<EventWithRelays>`, including unflushed updates, newest first
(`created_at` descending, then ID ascending). It applies each filter's `limit` and unions the
selected IDs.

A filter naming an ID gets that exact stored version. Other filters select a coordinate's current
version, using `latest(coordinate)`, and exclude versions at or before its deletion cutoff.
When no current pointer is retained, matching versions newer than the cutoff remain eligible.
Hard-deleted events are absent from all queries. A failed read returns an empty vector and is
counted.

## Read retained metadata

- `latest(coordinate)` returns `CoordinateState`: the current version's rank and deletion cutoff.
- `versions(coordinate)` returns every stored version, including replaced ones, newest first.
- `is_deleted(id, author)` checks an exact author-qualified ID-deletion marker.

These methods return `None` for failure. A default coordinate state and `Some(false)` are
successful absent results.

## Undo an unconfirmed publication

`stop(stopped, restored)` removes the stopped event and its deletion markers. A coordinate cutoff
is cleared only when it equals that deletion target's cutoff. If the current pointer names
`stopped`, it moves to `restored` or is cleared when `restored` is `None`.

The caller decides whether an event qualifies for stopping and supplies the version to restore.

## Supply a backend

`StoreBackend` provides `write`, `stop`, `read`, `latest`, `is_deleted` and `contains`. Physical
methods return the backend's error type. `write` and `stop` each receive one complete change;
their transaction and encoding are the backend's responsibility. `read` returns every stored
match without limits; the logical cache selects versions and applies limits afterward.
