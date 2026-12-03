# Data Model: `fava-router-hints`

All types live in `crates/routers/hints/src/lib.rs` (plus optional `src/uniffi.rs` under `feature = "uniffi"`). No changes are made to `fava-routing`, `fava`, `fava-events`, `fava-event-model`, or `fava-primitives` (assumes Plan `016-router-context-dag`'s `RouterContext::events()` is in place).

## Public Type

### `RelayHints`

```rust
#[derive(Clone)]
pub struct RelayHints {
    events: FavaEvents,
}

impl RelayHints {
    /// A router for [`FavaBuilder::routers`](fava::FavaBuilder::routers) that reads
    /// referenced-event provenance from [`RouterContext::events`](fava::RouterContext::events)
    /// once per route.
    pub fn build() -> PreparedRouter {
        PreparedRouter::new(|ctx| Self::new(ctx.events()))
    }

    fn new(events: FavaEvents) -> Self {
        Self { events }
    }
}
```

Implements `fava_routing::Router`:
- `open(&self, request: &RouteRequest) -> Box<dyn RouterWork>`: computes the complete destination list synchronously from `request` and at most one `self.events.query(&[FilterSnapshot::new().ids(ids)], None)` call, returning `Box::new(HintsWork { destinations })`.

## Private Type

### `HintsWork`

```rust
struct HintsWork {
    destinations: Vec<Destination>,
}

impl RouterWork for HintsWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: self.destinations.clone(),
            finished: true,
        }
    }
}
```

- `RouterWork::changes(&self)` uses the default `None` implementation (open-time snapshot never wakes).

## Hint & Provenance Extraction Matrix

| Request Variant | Source Inspected | Extracted Data | Cache Query? | Emitted `Destination` |
|---|---|---|---|---|
| `RouteRequest::Read(read)` | `filter.ids` | `EventId` | Yes (`ids` filter, `admitted_relays: None`) | `relay` from `EventWithRelays::relays`, `filters: read.filters().to_vec()`, `covers: {}` |
| `RouteRequest::Read(read)` | `filter.generic_tags["e"]`, `["q"]`, `["E"]` | `EventId::from_hex` | Yes (batched in same `ids` query) | Same as above |
| `RouteRequest::Publication(event)` | `["e", id, relay?, ..]` | `relay` (`RelayUrl::parse` at index `2`) + `id` (`EventId::from_hex` at index `1`) | Yes (for `id`, batched in one `ids` query) | `relay` from tag hint ∪ `EventWithRelays::relays`, `filters: []`, `covers: {}` |
| `RouteRequest::Publication(event)` | `["a", coord, relay?, ..]` | `relay` (`RelayUrl::parse` at index `2`) | No | `relay` from tag hint, `filters: []`, `covers: {}` |
| `RouteRequest::Publication(event)` (`kind == 1111`) | `["E", id, relay?, ..]` | `relay` (`RelayUrl::parse` at index `2`) + `id` (`EventId::from_hex` at index `1`) | Yes (batched in same `ids` query) | `relay` from tag hint ∪ `EventWithRelays::relays`, `filters: []`, `covers: {}` |
| `RouteRequest::Publication(event)` (`kind == 1111`) | `["A", coord, relay?, ..]` | `relay` (`RelayUrl::parse` at index `2`) | No | `relay` from tag hint, `filters: []`, `covers: {}` |

## Optional UniFFI Projection (`src/uniffi.rs`, `#[cfg(feature = "uniffi")]`)

```rust
#[fava_uniffi::export(name = "relayHints")]
fn uniffi_relay_hints() -> Arc<PreparedRouter> {
    Arc::new(RelayHints::build())
}
```
