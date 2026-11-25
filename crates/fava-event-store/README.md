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
# use fava_event_builder::{Draft, EventBuilder};
# use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE};
# use fava_event_store::{EventCache, EventStore};
# use fava_event_store_sqlite::SqliteStoreBackend;
# use fava_test_support::TestAccount;
let cache = EventStore::new(SqliteStoreBackend::open(":memory:")?);
# let author = TestAccount::new("author").public_key();
# let event = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hello").finalize(author).unwrap();
let record = EventWithRelays { event: Arc::new(event), relays: Default::default() };
cache.write(&EventChange { event: Some(record.clone()), ..Default::default() });

let found = cache.query(&[FilterSnapshot::new().id(record.id())], None);
assert_eq!(found, vec![record]);
println!("{}: {}", found[0].id(), found[0].event.content);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`write(&EventChange)` stores `change.event`, unions its relays and keeps a known signature.
It sets the coordinate pointer unless the change is `superseded`, adds the markers supplied
in `change.mark_deleted`, and hard-deletes `change.deletes`. Confirmed relay associations
contain only relays that accepted the event or returned it on a REQ. Current intended relays
are kept separately in the shared cache's memory; relay admission accepts either association.

Pending events, removals, coordinate state and author-qualified deletion markers are readable
by key. The writer applies changes in submission order; completing an older write preserves newer
pending changes.

The logical write boundary skips ephemeral events before enqueueing them. The rest of the change
still applies.

## Query events

`query(filters, admitted_relays)` returns `Vec<EventWithRelays>`, including unflushed updates,
newest first (`created_at` descending, then ID ascending). It applies each filter's `limit` and
unions the selected IDs. A filter without a limit gets its ID count when it names IDs, else `DEFAULT_QUERY_LIMIT` (500); an
explicit limit wins, even when larger. This holds for every query, one-shot reads included.

The backend reads the newest events per filter, then the cache drops what it must not return:
non-current versions, expired events, and, when `admitted_relays` is `Some`, events seen on none
of those relays. The cache does not read again to fill the vacated places, so fewer than `limit`
events can come back while more match. The answer is not a completeness guarantee. An expired
event it finds is also deleted, so it cannot linger in storage.

A filter naming an ID gets that exact stored version. Other filters select a coordinate's current
version, using `latest(coordinate)`, and exclude versions at or before its deletion cutoff.
When no current pointer is retained, matching versions newer than the cutoff remain eligible.
Hard-deleted events are absent from all queries. A failed read returns an empty vector and is
counted.

## Read retained metadata

- `latest(coordinate)` returns `CoordinateState`: the current version's rank and deletion cutoff.
- `versions(coordinate)` returns every stored version, including replaced ones, newest first.
- `is_deleted(id, author)` checks an exact author-qualified ID-deletion marker.

- `count()` returns how many events are stored: replaced versions and not-yet-found expired
  events included; ephemeral events, deletion markers and coordinate records not. It reads the
  backend, so a write still queued is not counted yet.

```rust,ignore
let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(backend));
cache.count();  // Some(48_213)
```

These methods return `None` for failure. A default coordinate state and `Some(false)` are
successful absent results.

## Undo an unconfirmed publication

`stop(stopped, restored, unmark)` removes the stopped event and the supplied markers. A coordinate
cutoff clears only when it equals the supplied cutoff. If the current pointer names
`stopped`, it moves to `restored` or is cleared when `restored` is `None`.

The caller decides whether an event qualifies for stopping and supplies the markers to clear
and the version to restore.

## Supply a backend

`StoreBackend` provides `write`, `stop`, `read`, `latest`, `is_deleted` and `count`. Physical
methods return the backend's error type. `write` and `stop` each receive one complete change;
their transaction and encoding are the backend's responsibility. `read` returns, per
filter, the newest `limit` matches (every match when a filter has no limit), ordered by
`created_at` descending so an index can serve the limit; the logical cache selects versions,
expiry and relays afterward.

## Swift

With the `uniffi` feature the crate exports `AnyEventCache`, an empty trait with `EventCache` as
supertrait, which a cache crate implements and hands out as an `Arc<dyn AnyEventCache>`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
