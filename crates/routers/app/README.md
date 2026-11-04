# fava-router-app

`AppRouter` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract)
that puts an app's configured relays in every route. The app lists it wherever it wants those
relays included, usually first.

- A **read** gets each relay with all the read's filters, unnarrowed.
- A **publication** gets each relay, with no filters.
- It **covers no one**, so a later router such as `fava-router-fallback` still covers the authors
  and recipients nothing else covers.
- `AppRouter::new(relays)` gives the starting list. `AppRouter` is a cheap handle: clones share
  one list, so the app keeps a clone after installing it, or asks `fava.router::<AppRouter>()`.
  `relays()` reads the list (`Live<BTreeSet<RelayUrl>>`); `add(relay)`, `remove(&relay)` and
  `set(relays)` change it.
- `add` and the relays new in `set` reach routes already open: every route re-reads the list when
  it changes. A route only grows, so `remove` and the relays `set` drops affect only routes opened
  afterwards; open routes keep them.
- It starts no lookups, makes no connections, wakes routes only when its list changes, and always
  reports `finished: true`.

```rust
# #[tokio::main(flavor = "current_thread")]
# async fn main() {
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, RelayUrl};
use fava_router_app::AppRouter;
use fava_routing::{FavaRouting, RouteRequest, Routers};
use fava_test_support::TestAccount;

let app: RelayUrl = "wss://app.example".parse().unwrap();
let filter = FilterSnapshot::new()
    .kind(KIND_TEXT_NOTE)
    .authors([TestAccount::new("alice").public_key()]);

let routing = FavaRouting::new();
routing.install(Routers::new().with(AppRouter::new([app.clone()])));

let route = routing.route(RouteRequest::read([filter.clone()]));
let state = route.snapshot();
assert_eq!(state.destinations().len(), 1);
assert_eq!(state.destinations()[0].relay(), &app);
assert_eq!(state.destinations()[0].filters(), &[filter]);

// Handles share the list: adding through a clone reaches the open route.
let other: RelayUrl = "wss://other.example".parse().unwrap();
let handle = routing.router::<AppRouter>();
handle.add(other.clone());
assert!(handle.relays().snapshot().contains(&other));
# }
```

An exclusive relay set bypasses routing; `on_relays` adds its relays to routed picks.

## API

```text
#[derive(Debug, Clone)] // clones share one relay list
struct AppRouter;
impl AppRouter {
    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self // the starting list
    fn relays(&self) -> Live<BTreeSet<RelayUrl>>
    fn add(&self, relay: RelayUrl)                 // open routes gain it
    fn remove(&self, relay: &RelayUrl)             // only later routes lack it
    fn set(&self, relays: impl IntoIterator<Item = RelayUrl>) // open routes gain the new ones
}
impl Router for AppRouter { .. }
```

See [fava-routing](../../docs/specs/routing.md) (A11) for the built-in router table this belongs to.
