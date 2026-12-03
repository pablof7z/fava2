# Data Model: Outbox Router Cache & Relay-List State Machine Correctness

This plan builds on [`016-router-context-dag`](../016-router-context-dag/data-model.md)'s `RouterContext` (`OutboxRouter::Shared.ctx`) and keeps `fava-routing`'s public contracts unchanged.

## `fava-router-outbox`

### `Entry`, `RoutePins`, and `Searches` (`crates/routers/outbox/src/lib.rs`)

```rust
struct Entry {
    state: State,
    held: Option<AbortHandle>,
    lookup: Weak<Lookup>,
    /// Number of currently open `OutboxWork` instances referencing this key.
    active_routes: usize,
}

/// Decrements `Entry::active_routes` for every key a route opened when the route drops.
struct RoutePins {
    shared: Arc<Shared>,
    keys: BTreeSet<PublicKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IndexerAnswer {
    Eose,
    Closed,
}

#[derive(Default)]
struct Searches {
    subscriptions: Vec<(RelayUrl, Subscription)>,
    answers: BTreeMap<RelayUrl, IndexerAnswer>,
    concluded: bool,
}
```

### State Transitions for `Entry` and `Lookup`

| Trigger | `Entry.state` | `Entry.active_routes` | `Searches.answers` / `concluded` | `RouterObservation.finished` for key |
|---|---|---|---|---|
| `open_for`: cache hit in `entries` | Unchanged | `+1` | If `Pending` and prior `lookup` is `concluded` (`CLOSED`), start fresh `Lookup` | `true` if `List`/`NoList`, else `lookup.is_concluded()` |
| `open_for`: unknown key, local cache backfill finds kind `10002` | `List(Arc<RelayList>)` | `1` | No `Lookup` created for this key | `true` |
| `open_for`: unknown key, local cache miss | `Pending` | `1` | Shared `Lookup` created; `concluded = false` | `false` |
| Indexer sends `EOSE` | Unchanged until all indexers answer; then `Pending -> NoList` if all answered `Eose` | Unchanged | `answers.insert(relay, Eose)` | `true` once every current indexer answered |
| Indexer sends `CLOSED` | Remains `Pending` (never written as `NoList`) | Unchanged | `answers.entry(relay).or_insert(Closed)`; `concluded = true` once all current indexers answered | `true` for current route once `concluded == true` |
| `OutboxRouter::add(new_indexer)` while `Pending` | `Pending` | Unchanged | `concluded = false`; searches `new_indexer` | `false` until `new_indexer` answers |
| `OutboxWork` drops (`RoutePins::drop`) | Unchanged (`peek_mut`) | `-1` | Unchanged | N/A |
| `Lookup::drop` (last route holding lookup drops) | If still `Pending` and `active_routes == 0` (and no newer lookup replaced it), pop entry and abort `held` | `0` | Drops indexer subscriptions | N/A |
| `evict_unused` | Evicts LRU entries only when `active_routes == 0 && lookup.strong_count() == 0` | `0` | N/A | N/A |

### `RelayList::parse`

Order-preserving deduplication of `read: Vec<RelayUrl>` and `write: Vec<RelayUrl>` using `RelayUrl`'s normalized `PartialEq` before `writes(list, maximum)` slices `.take(maximum)`.
