# fava-routing

`fava-routing` is the shared engine that turns an app's ordered list of routers into one retained,
growing set of relay destinations per read or publication. It picks no relays itself, knows nothing
about NIP-65, indexers or fallback policy, and imports no router crate.

Two audiences use this crate differently:

- **An app** installs `Routers` built from router crates (or its own) and reads the resulting
  `Route` for each `FavaSubscriptions`/`FavaPublications` request. Most apps never implement `Router`
  themselves.
- **A router implementor** — including `fava-router-app`, `fava-router-outbox`, `fava-router-fallback`, or an app's own
  router — implements `Router`/`RouterWork` against the contract below.

## Requesting a route

```rust
use fava_routing::RouteRequest;
use fava_event_builder::{Draft, EventBuilder};
use fava_test_support::TestAccount;
use fava_primitives::{FilterSnapshot, KIND_TEXT_NOTE, Tag};

// A read: its filters.
let read = RouteRequest::read([FilterSnapshot::new().kind(KIND_TEXT_NOTE)]);
assert_eq!(read.as_read().unwrap().filters().len(), 1);
assert!(read.as_publication().is_none());

// A publication: the retained event snapshot at route-open time, including before signing.
let author = TestAccount::new("author").public_key();
let recipient = TestAccount::new("recipient").public_key();
let unsigned = EventBuilder::new().kind(KIND_TEXT_NOTE).set_content("hi")
    .tag(Tag::parse(["p", &recipient.to_hex()]).unwrap())
    .finalize(author).unwrap();
let publication = RouteRequest::publication(unsigned.clone());
assert_eq!(publication.as_publication().unwrap().id, unsigned.id);
assert!(publication.as_read().is_none());

// `recipients` extracts a publication's recipient pubkeys (excluding kind:3 and 10000..=19999,
// skipping inbox fan-out at >= 5 distinct valid recipients, and including uppercase `P` on kind:1111).
assert_eq!(fava_routing::recipients(publication.as_publication().unwrap()), [recipient].into());
```

## Writing a router

A `Router` opens one `RouterWork` per request; the engine calls `RouterWork::routes` once at open
and again each time `RouterWork::changes()` wakes, in the app's router order, passing each router
the destinations every earlier router has picked so far in that pass.

```rust
use std::collections::BTreeSet;

use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, FavaRouting,
};
use fava_primitives::{FilterSnapshot, RelayUrl};

struct FixedRelay(RelayUrl);

impl Router for FixedRelay {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FixedRelayWork {
            relay: self.0.clone(),
            filters: request
                .as_read()
                .map(|read| read.filters().to_vec())
                .unwrap_or_default(),
        })
    }
}

struct FixedRelayWork {
    relay: RelayUrl,
    filters: Vec<FilterSnapshot>,
}

impl RouterWork for FixedRelayWork {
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
let routing = FavaRouting::new();
routing.install(Routers::new().with(FixedRelay(primary.clone())));

let route = routing.route(RouteRequest::read([FilterSnapshot::new()]));
let state = route.snapshot();
assert_eq!(state.destinations()[0].relay(), &primary);
assert!(state.finished());
```

(`FixedRelay` above is this README's own stand-in, written only against the public `Router`
contract; the built-in version is `fava-router-app`'s `AppRouter`, which takes any number of relays,
changeable at run time, and puts them in every read and publication route.)

`Destination { relay, filters, covers }` names one pick: `filters` are the filters to send that
relay for a read (publications leave it empty — a publication has one event, not per-relay
filters); `covers` names the pubkeys this destination serves (authors or `#p`-tagged pubkeys for
reads, the author or `p`-tagged recipients for publications). A later router in the same pass receives every earlier `Destination` and may use
`covers` to avoid re-picking pubkeys already served — see `fava-router-fallback`, which is the
built-in example of a router that reads `earlier` this way.

`RouterWork::changes() -> Option<Changes>` (from `fava-live`) wakes the engine to call `routes`
again when the answer may differ; returning `None` (the trait's default) means the answer never
changes for this request's lifetime. Before the first `routes()` call runs at all, the engine has
already armed every work's `changes()` cursor, so there is no gap in which an update could land
and go unnoticed before the first pass.

## Multiple passes

The engine reruns every router, in order, each time any router's `changes()` wakes.

```rust
use std::collections::BTreeSet;

use fava_live::{Changes, Live, Value};
use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, FavaRouting,
};
use fava_primitives::{FilterSnapshot, RelayUrl};

// Always present from the first pass, covering nobody specifically (same shape as `FixedRelay`).
struct Fixed(RelayUrl);
impl Router for Fixed {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(FixedWork {
            relay: self.0.clone(),
            filters: request.as_read().map(|read| read.filters().to_vec()).unwrap_or_default(),
        })
    }
}
struct FixedWork { relay: RelayUrl, filters: Vec<FilterSnapshot> }
impl RouterWork for FixedWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation {
            destinations: vec![Destination { relay: self.relay.clone(), filters: self.filters.clone(), covers: BTreeSet::new() }],
            finished: true,
        }
    }
}

// Nothing until `found` is set, then one relay — `changes()` wakes the engine when it is.
struct Discovered(Value<Option<RelayUrl>>);
impl Router for Discovered {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(DiscoveredWork {
            live: self.0.live(),
            filters: request.as_read().map(|read| read.filters().to_vec()).unwrap_or_default(),
        })
    }
}
struct DiscoveredWork { live: Live<Option<RelayUrl>>, filters: Vec<FilterSnapshot> }
impl RouterWork for DiscoveredWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let found = self.live.snapshot();
        RouterObservation {
            destinations: found
                .iter()
                .map(|relay| Destination { relay: relay.clone(), filters: self.filters.clone(), covers: BTreeSet::new() })
                .collect(),
            finished: found.is_some(),
        }
    }
    fn changes(&self) -> Option<Changes> {
        Some(self.live.changes())
    }
}

# #[tokio::main]
# async fn main() {
let fixed: RelayUrl = "wss://fixed.example".parse().unwrap();
let found = Value::new(None);
let routing = FavaRouting::new();
routing.install(Routers::new().with(Fixed(fixed.clone())).with(Discovered(found.clone())));

let route = routing.route(RouteRequest::read([FilterSnapshot::new()]));
let mut live = route.live();

// First pass: `Discovered` hasn't found its relay, so only `Fixed`'s pick is in, and the route
// isn't finished (`Discovered`'s own `finished: false` still holds the whole route back).
let first = live.snapshot();
assert_eq!(first.destinations().len(), 1);
assert_eq!(first.destinations()[0].relay(), &fixed);
assert!(!first.finished());
let revision_before = first.revision();

// Setting the value fires `Discovered`'s armed `changes()` cursor, which reruns every router.
let discovered: RelayUrl = "wss://discovered.example".parse().unwrap();
found.set(Some(discovered.clone())).unwrap();
live.changed().await.unwrap();

let second = live.snapshot();
assert!(second.revision().get() > revision_before.get());
assert!(second.finished()); // both routers now report finished
// `Fixed`'s pass-one pick is retained, not replaced, alongside the newly discovered relay.
let relays: BTreeSet<_> = second.destinations().iter().map(|d| d.relay().clone()).collect();
assert_eq!(relays, BTreeSet::from([fixed.clone(), discovered.clone()]));
# }
```

## The route

`FavaRouting::route(request)` returns a `Route` at once: the first pass already ran, inside `route()`,
against every currently installed router's in-memory state. `Route` is a cheap `Clone` handle (all
clones share the same underlying registration and router work); read it with:

- `Route::snapshot() -> Arc<RouteState>` — the current `revision`, `destinations()` (each a
  `SelectedDestination` with `relay()` and, for reads, `filters()`), and `finished()`.
- `Route::live() -> Live<RouteState>` (from `fava-live`) — `snapshot()`/`changed().await` (needs a
  `mut` binding) to wait for the next update instead of polling, as shown above.
- `Route::downgrade() -> WeakRoute` — a non-retaining reference, for holding a route's identity
  (e.g. in a query-source index) without keeping its router work alive; `WeakRoute::upgrade()`
  returns `Some(Route)` only while some other handle still retains it.

`RouteState::destinations()` is ordered by relay URL, not by router or pick order. A relay named by more than one router, or by the same router across more than one pass,
keeps exactly one `SelectedDestination`, whose `filters()` is the deduplicated union of every
filter any router sent that relay, iterated in `FilterSnapshot`'s own order. `RouteState::revision()` is a
`RouteRevision`, a plain counter (`.get() -> u64`) that increases whenever `destinations` or
`finished` actually changed since the last update.

A route's `destinations` only ever grow: a relay or filter one router adds is never later removed,
even if that router's own answer stops including it. `finished()` does **not** share that
one-way guarantee — it is recomputed from every router's current answer on every pass, so it can report `true` and later `false` again for the same route if a
router's own completeness regresses (`fava-router-outbox` is a real example: an entry evicted from
its cache goes back to unresolved, and a route naming that pubkey stops being finished until it
resolves again).

Dropping the last `Route`/`Live` handle that retains a route's registration drops that route's
router work (and aborts its background wake task, if it has one); routing does not own relay
connections.

An app does not construct or install a `FavaRouting`: `Fava::builder` owns one and installs the
app's `PreparedRouter` list into it.

`FavaRouting::router::<R>()` (and `Fava::router::<R>()`) returns `Some` clone of the installed router
of type `R`, the first one in routing order. For a router whose clones share state, such as
`AppRouter`, `OutboxRouter` and `FallbackRouter`, the clone is a handle to the installed router, so the app
keeps none of its own. `R` must be `Router + Clone`. It returns `None` when no router of type `R` is
installed, routers not installed yet included.

`FavaRouting::install(routers)` installs the routers exactly once; it **panics** if called twice.
`FavaBuilder::build` calls it after building every router. Routes opened earlier, by a subscription a router
started while being built, stay unrouted until install runs.

## API

```text
impl RouteRequest {
    fn read(filters: impl IntoIterator<Item = FilterSnapshot>) -> Self
    fn publication(event: impl Into<Event>) -> Self
    fn as_read(&self) -> Option<&ReadRouteRequest>
    fn as_publication(&self) -> Option<&Event>
}
enum RouteRequest { Read(ReadRouteRequest), Publication(Arc<Event>) }

impl ReadRouteRequest {
    fn filters(&self) -> &[FilterSnapshot]
}

fn recipients(event: &Event) -> BTreeSet<PublicKey>

struct Destination { relay: RelayUrl, filters: Vec<FilterSnapshot>, covers: BTreeSet<PublicKey> }

trait Router: Send + Sync + 'static {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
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
    fn filters(&self) -> &[FilterSnapshot] // reads only; empty for publications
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

impl FavaRouting { // Clone; all clones share one engine
    fn new() -> Self
    fn install(&self, routers: Routers) // panics if called twice
    fn router<R: Router + Clone>(&self) -> Option<R> // first installed R; None if none
    fn route(&self, request: RouteRequest) -> Route
}
```

`fava-routing` re-exports nothing; an external crate names `Changes`/`Live` from `fava-live`,
`Event` from `fava-primitives`, and `FilterSnapshot`/`PublicKey`/`RelayUrl` from `fava-primitives`
on its own. See [fava-routing](../../docs/specs/routing.md) for the system-wide design this engine
implements, including the built-in routers' exact relay-selection rules.
