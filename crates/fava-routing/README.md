# fava-routing

`fava-routing` is the shared engine that turns an app's ordered list of routers into one retained,
growing set of relay destinations per read or publication. It picks no relays itself, knows nothing
about NIP-65, indexers or fallback policy, and imports no router crate — `fava-router-outbox` and
`fava-router-fallback` are ordinary consumers of its `Router` trait, not special cases.

Two audiences use this crate differently:

- **An app** installs `Routers` built from router crates (or its own) and reads the resulting
  `Route` for each `Subscriptions`/`Publications` request. Most apps never implement `Router`
  themselves.
- **A router implementor** — including `fava-router-outbox`, `fava-router-fallback`, or an app's own
  router — implements `Router`/`RouterWork` against the contract below.

## Requesting a route

```rust
use fava_routing::RouteRequest;
use nostr::prelude::{EventBuilder, EventId, FinalizeEvent, Filter, Keys, Kind, Nip19Event, Tag};

// A read: its filters and the NIP-19 `nevent` references whose relay hints a router may use.
let read = RouteRequest::read(
    [Filter::new().kind(Kind::TextNote)],
    [Nip19Event::new(EventId::from_slice(&[0u8; 32]).expect("32-byte id"))],
);
assert_eq!(read.as_read().unwrap().filters().len(), 1);
assert!(read.as_publication().is_none());

// A publication: the retained event snapshot at route-open time, including before signing.
let keys = Keys::generate();
let unsigned = EventBuilder::new(Kind::TextNote, "hi")
    .tag(Tag::parse(["p", &keys.public_key().to_hex()]).unwrap());
let signed = unsigned.finalize(&keys).unwrap();
let publication = RouteRequest::publication(signed.clone());
assert_eq!(publication.as_publication().unwrap().id, signed.id);
assert!(publication.as_read().is_none());

// `recipients` extracts the `p`-tagged public keys a publication router routes against.
assert_eq!(fava_routing::recipients(publication.as_publication().unwrap()), [keys.public_key()].into());
```

`RouteRequest::publication` takes the event by value at the moment the route opens — it is a fixed
snapshot shared with every router, unaffected by anything that happens to the event afterward
(including signing it later, if it was still unsigned when the route opened).
`RouteRequest::Read`/`RouteRequest::Publication` are both public variants; `as_read`/`as_publication`
are the ergonomic accessors, but matching on the enum directly works too.

## Writing a router

A `Router` opens one `RouterWork` per request; the engine calls `RouterWork::routes` once at open
and again each time `RouterWork::changes()` wakes, in the app's router order, passing each router
the destinations every earlier router has picked so far in that pass.

```rust
use std::collections::BTreeSet;

use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use nostr::prelude::{Filter, RelayUrl};

struct AppRelay(RelayUrl);

impl Router for AppRelay {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(AppRelayWork {
            relay: self.0.clone(),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

struct AppRelayWork {
    relay: RelayUrl,
    filters: Vec<Filter>,
}

impl RouterWork for AppRelayWork {
    // Answers from memory only: no network, no disk, no waiting. Destinations and discovery
    // completion come from the same state read, and `changes()` (not overridden here, so it
    // defaults to `None`) would wake the engine to call `routes` again if the answer could change.
    fn routes(&self, _earlier: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![Destination {
                relay: self.relay.clone(),
                filters: self.filters.clone(),
                covers: BTreeSet::new(),
            }],
            finished: true,
        }
    }
}

let primary: RelayUrl = "wss://app.example".parse().expect("valid relay URL");
let routing = Routing::new();
routing.install(Routers::new().with(AppRelay(primary.clone())));

let route = routing.route(RouteRequest::read([Filter::new()], []));
let state = route.snapshot();
assert_eq!(state.destinations()[0].relay(), &primary);
assert!(state.finished());
```

`Destination { relay, filters, covers }` names one pick: `filters` are the filters to send that
relay for a read (publications leave it empty — a publication has one event, not per-relay
filters); `covers` names the pubkeys this destination serves (authors for reads, the author or
`p`-tagged recipients for publications) — an empty set covers no one in particular but the
destination is still included (`AppRelay` above always covers nobody specifically; it is still
routed to). A later router in the same pass receives every earlier `Destination` and may use
`covers` to avoid re-picking pubkeys already served — see `fava-router-fallback`, which is the
built-in example of a router that reads `earlier` this way.

`RouterWork::changes() -> Option<Changes>` (from `fava-live`) wakes the engine to call `routes`
again when the answer may differ; returning `None` (the trait's default) means the answer never
changes for this request's lifetime. The engine arms every work's `changes()` cursor before the
first `routes()` pass, so an update that lands between opening and arming is not lost.

`Router::shutdown()` synchronously stops the router's admission of new work; its default is `async
{}` and is correct only for a router that starts no background work of its own (like `AppRelay`
above). A router that does (like `fava-router-outbox`) returns a future that completes once that
work's own task destructors have run; `Routing::shutdown` awaits every installed router's future.

## The route

```rust
use fava_routing::{RouteRequest, Routers, Routing};
use nostr::prelude::Filter;

let routing = Routing::new();

// A route opened before routers are installed stays empty (not finished) until they arrive.
let early = routing.route(RouteRequest::read([Filter::new()], []));
assert!(!early.snapshot().finished());

// Installing even an empty router list resolves every route already waiting on it: zero routers
// is vacuously finished, with nothing picked.
routing.install(Routers::new());
assert!(early.snapshot().finished());
assert!(early.snapshot().destinations().is_empty());

// A route's identity can be held without keeping its router work alive.
let weak = early.downgrade();
drop(early);
assert!(weak.upgrade().is_none());
```

`Routing::route(request)` returns a `Route` at once: the first pass already ran, inside `route()`,
against every currently installed router's in-memory state. `Route` is a cheap `Clone` handle (all
clones share the same underlying registration and router work); read it with:

- `Route::snapshot() -> Arc<RouteState>` — the current `revision`, `destinations()` (each a
  `SelectedDestination` with `relay()` and, for reads, `filters()`), and `finished()`.
- `Route::live() -> Live<RouteState>` (from `fava-live`) — `snapshot()`/`changed().await` to wait
  for the next update instead of polling.
- `Route::downgrade() -> WeakRoute` — a non-retaining reference, for holding a route's identity
  (e.g. in a query-source index) without keeping its router work alive; `WeakRoute::upgrade()`
  returns `Some(Route)` only while some other handle still retains it.

`RouteState::revision()` is a `RouteRevision`, a plain monotonic counter (`.get() -> u64`) that
increases every time `destinations` or `finished` actually changes; it carries no other meaning. A
route only grows: a relay or filter one router adds is never removed by a later pass, even if that
router's own answer would no longer include it, and `finished()` only ever moves from `false` to
`true` for a given route. Dropping the last `Route`/`Live` handle that retains a route's
registration drops that route's router work (and aborts its background wake task, if it has one);
a REQ another route or subscription still holds open stays open — routing does not own relay
connections.

`Routing::install(routers)` installs the app's routers exactly once; it **panics** if called twice,
or after `Routing::shutdown()`. Install it right after building `Fava`, before opening any route
whose correctness depends on routers being present (routes opened earlier simply stay unrouted
until install runs, as shown above).

`Routing::shutdown() -> impl Future<Output = ()>` closes every open route (ending their live
updates — final snapshots stay readable), drops the installed routers, and awaits every router's
own `Router::shutdown()` future plus any background tasks routing itself tracks. Call it once,
during app shutdown; a route whose `Route` handle is still held keeps compiling and reading its
last snapshot, but receives no further updates after `shutdown()` returns.

## API

```text
impl RouteRequest {
    fn read(filters: impl IntoIterator<Item = Filter>, event_references: impl IntoIterator<Item = Nip19Event>) -> Self
    fn publication(event: impl Into<Event>) -> Self
    fn as_read(&self) -> Option<&ReadRouteRequest>
    fn as_publication(&self) -> Option<&Event>
}
enum RouteRequest { Read(ReadRouteRequest), Publication(Arc<Event>) }

impl ReadRouteRequest {
    fn filters(&self) -> &[Filter]
    fn event_references(&self) -> &[Nip19Event]
}

fn recipients(event: &Event) -> BTreeSet<PublicKey>

struct Destination { relay: RelayUrl, filters: Vec<Filter>, covers: BTreeSet<PublicKey> }

trait Router: Send + Sync + 'static {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> { .. } // default: no-op
}

struct RouterObservation { destinations: Vec<Destination>, finished: bool }

trait RouterWork: Send + Sync {
    fn routes(&self, earlier: &[Destination]) -> RouterObservation;
    fn changes(&self) -> Option<Changes> { .. } // default: None, never wakes
}

impl Routers {
    fn new() -> Self
    fn with<R: Router>(mut self, router: R) -> Self
}

impl RouteRevision {
    fn get(self) -> u64
}

impl SelectedDestination {
    fn relay(&self) -> &RelayUrl
    fn filters(&self) -> &[Filter] // reads only; empty for publications
}

impl RouteState {
    fn revision(&self) -> RouteRevision
    fn finished(&self) -> bool
    fn destinations(&self) -> &[SelectedDestination]
}

impl Route { // Clone
    fn snapshot(&self) -> Arc<RouteState>
    fn live(&self) -> Live<RouteState>
    fn downgrade(&self) -> WeakRoute
}

impl WeakRoute { // Clone
    fn upgrade(&self) -> Option<Route>
}

impl Routing { // Clone; all clones share one engine
    fn new() -> Self
    fn install(&self, routers: Routers) // panics if called twice or after shutdown
    fn route(&self, request: RouteRequest) -> Route
    fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static
}
```

`fava-routing` re-exports nothing; an external crate names `Changes`/`Live` from `fava-live`,
`Event` from `fava-event-model`, and `Filter`/`PublicKey`/`RelayUrl`/`Nip19Event` from `nostr` on
its own. See [routing](../../docs/specs/routing.md) for the system-wide design this engine
implements, including the built-in routers' exact relay-selection rules.
