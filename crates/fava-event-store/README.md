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
# use fava_event_builder::EventBuilder;
# use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
# use fava_event_store::{EventCache, EventStore};
# use fava_event_store_sqlite::SqliteStoreBackend;
# use fava_test_support::TestAccount;
let cache = EventStore::new(SqliteStoreBackend::open(":memory:")?);
# let author = TestAccount::new("author").public_key();
# let event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello").finalize(author).unwrap();
let record = EventWithRelays { event: Arc::new(event), relays: Default::default() };
cache.write(&[EventChange { event: Some(record.clone()), ..Default::default() }]);

let found = cache.query(&[FilterSnapshot::new().id(record.id())], None)?;
assert_eq!(found, vec![record]);
println!("{}: {}", found[0].id(), found[0].event.content);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`write(&[EventChange])` makes each submission's changes visible together before physical storage.
It stores each `change.event`, unions its relays and keeps a known signature.
It sets the coordinate pointer unless the change is `superseded`, adds the markers supplied
in `change.mark_deleted`, and hard-deletes `change.deletes` and `change.replaces`. Confirmed
relay associations contain only relays that accepted the event or returned it on a REQ. Current
intended relays are kept separately in the shared cache's memory; relay admission accepts either
association.

Pending events, removals, coordinate state and author-qualified deletion markers are readable
by key. The writer applies changes in submission order; completing an older write preserves newer
pending changes. Call `flush()` to wait for all previously submitted writes to reach the backend.

The logical write boundary skips ephemeral events before enqueueing them. The rest of the change
still applies.

## Query events

`query(filters, admitted_relays)` returns `Result<Vec<EventWithRelays>, CacheError>`, including
unflushed updates, newest first (`created_at` descending, then ID ascending). It applies each
filter's `limit` and unions the selected IDs. A filter without a limit gets its ID count when it
names IDs, else `DEFAULT_QUERY_LIMIT` (500); an explicit limit wins, even when larger. This holds
for every query, one-shot reads included.

The backend filters out expired events before applying `limit` and reads the newest matches per
filter. The cache drops unflushed expired events (deleting them so they cannot linger), excludes
events at or before their coordinate's deletion cutoff on non-ID filters, and when
`admitted_relays` is `Some`, keeps only events seen on or intended for one of those relays.
Hard-deleted events (including replaced versions) are absent from all queries. Backend read
failures return `Err(CacheError)`.

## Read retained metadata

- `latest(coordinate)` returns `Result<CoordinateState, CacheError>`: the current version's rank
  and deletion cutoff.
- `is_deleted(id, author)` checks an exact author-qualified ID-deletion marker.
- `count()` returns how many events are stored: not-yet-found expired events included; ephemeral
  events, deletion markers and coordinate records not. It reads the backend, so a write still
  queued is not counted yet.
- `resolve_deletions(cache, targets)` resolves NIP-09 `Id` (author-verified) and `Coordinate`
  (current version `<= before`) deletion targets into the event IDs to hard-delete.

```rust,ignore
let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
cache.count()?;  // 48_213
```

These methods return `Err(CacheError)` for backend failure. A default coordinate state and
`Ok(false)` are successful absent results.

## Undo an unconfirmed publication

`stop(stopped, unmark)` removes the stopped event and the supplied markers. A coordinate cutoff
clears only when it equals the supplied cutoff. If the current pointer names `stopped`, it is
cleared.

The caller decides whether an event qualifies for stopping and supplies the markers to clear.

## Supply a backend

`StoreBackend` provides `write`, `stop`, `read`, `latest`, `is_deleted` and `count`. Physical
methods return the backend's error type. `write` and `stop` each receive one complete change;
their transaction and encoding are the backend's responsibility. `read` excludes expired events
before applying `limit` and returns, per filter, the newest `limit` matches (every match when a
filter has no limit), ordered by `created_at` descending so an index can serve the limit.

## Swift

With the `uniffi` feature the crate exports `AnyEventCache`, an empty trait with `EventCache` as
supertrait, which a cache crate implements and hands out as an `Arc<dyn AnyEventCache>`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
