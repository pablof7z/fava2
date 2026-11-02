# fava-router-app

`AppRelays` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract)
that puts an app's configured relays in every route. The app lists it wherever it wants those
relays included, usually first.

- A **read** gets each relay with all the read's filters, unnarrowed.
- A **publication** gets each relay, with no filters.
- It **covers no one**, so a later router such as `fava-router-fallback` still covers the authors
  and recipients nothing else covers.
- The relay set is fixed by `AppRelays::new(relays)`. A route only grows, so a router cannot take a
  relay back from routes already open; there is no `add`.
- It starts no lookups, makes no connections, never wakes a route, and always reports
  `finished: true`.

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use fava_primitives::{FilterSnapshot, Kind, RelayUrl};
use fava_router_app::AppRelays;
use fava_routing::{FavaRouting, RouteRequest, Routers};
use fava_test_support::TestAccount;

let app: RelayUrl = "wss://app.example".parse().unwrap();
let filter = FilterSnapshot::new()
    .kind(Kind::TEXT_NOTE)
    .authors([TestAccount::new("alice").public_key()]);

let routing = FavaRouting::new();
routing.install(Routers::new().with(AppRelays::new([app.clone()])));

let route = routing.route(RouteRequest::read([filter.clone()]));
let state = route.snapshot();
assert_eq!(state.destinations().len(), 1);
assert_eq!(state.destinations()[0].relay(), &app);
assert_eq!(state.destinations()[0].filters(), &[filter]);
# }
```

An exclusive relay set bypasses routing; `on_relays` adds its relays to routed picks.

## API

```text
#[derive(Debug, Clone)]
struct AppRelays;
impl AppRelays {
    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self
}
impl Router for AppRelays { .. }
```

See [fava-routing](../../docs/specs/routing.md) (A11) for the built-in router table this belongs to.
