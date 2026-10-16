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
    filters: Vec<Filter>,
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
let routing = Routing::new();
routing.install(Routers::new().with(FixedRelay(primary.clone())));

let route = routing.route(RouteRequest::read([Filter::new()], []));
let state = route.snapshot();
assert_eq!(state.destinations()[0].relay(), &primary);
assert!(state.finished());
```

(`FixedRelay` above is this README's own stand-in, written only against the public `Router`
contract; fava2 has no built-in "app relays" router under `crates/` yet — see
[routing](../../docs/specs/routing.md) for what's merged versus still planned.)

`Destination { relay, filters, covers }` names one pick: `filters` are the filters to send that
relay for a read (publications leave it empty — a publication has one event, not per-relay
filters); `covers` names the pubkeys this destination serves (authors for reads, the author or
`p`-tagged recipients for publications) — an empty set covers no one in particular but the
destination is still included (`FixedRelay` above always covers nobody specifically; it is still
routed to). A later router in the same pass receives every earlier `Destination` and may use
`covers` to avoid re-picking pubkeys already served — see `fava-router-fallback`, which is the
built-in example of a router that reads `earlier` this way.

`RouterWork::changes() -> Option<Changes>` (from `fava-live`) wakes the engine to call `routes`
again when the answer may differ; returning `None` (the trait's default) means the answer never
changes for this request's lifetime. Before the first `routes()` call runs at all, the engine has
already armed every work's `changes()` cursor, so there is no gap in which an update could land
and go unnoticed before the first pass.

`Router::shutdown()` synchronously stops the router's admission of new work; its default is `async
{}` and is correct only for a router that starts no background work of its own (like `FixedRelay`
above). A router that does (like `fava-router-outbox`) returns a future that completes once that
work's own task destructors have run; `Routing::shutdown` awaits every installed router's future.

## Multiple passes

The engine reruns every router, in order, each time any router's `changes()` wakes — not just
once at open. Destinations only ever accumulate across passes (one router's earlier pick is never
taken away by a later pass), but **`finished` is read fresh on every pass and can move in either
direction**: it reports whatever the routers currently say, not a one-way latch.

```rust
use std::collections::BTreeSet;

use fava_live::{Changes, Live, Value};
use fava_routing::{
    Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing,
};
use nostr::prelude::{Filter, RelayUrl};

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
struct FixedWork { relay: RelayUrl, filters: Vec<Filter> }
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
struct DiscoveredWork { live: Live<Option<RelayUrl>>, filters: Vec<Filter> }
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
let routing = Routing::new();
routing.install(Routers::new().with(Fixed(fixed.clone())).with(Discovered(found.clone())));

let route = routing.route(RouteRequest::read([Filter::new()], []));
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

`Routing::route(request)` returns a `Route` at once: the first pass already ran, inside `route()`,
against every currently installed router's in-memory state. `Route` is a cheap `Clone` handle (all
clones share the same underlying registration and router work); read it with:

- `Route::snapshot() -> Arc<RouteState>` — the current `revision`, `destinations()` (each a
  `SelectedDestination` with `relay()` and, for reads, `filters()`), and `finished()`.
- `Route::live() -> Live<RouteState>` (from `fava-live`) — `snapshot()`/`changed().await` (needs a
  `mut` binding) to wait for the next update instead of polling, as shown above.
- `Route::downgrade() -> WeakRoute` — a non-retaining reference, for holding a route's identity
  (e.g. in a query-source index) without keeping its router work alive; `WeakRoute::upgrade()`
  returns `Some(Route)` only while some other handle still retains it.

`RouteState::destinations()` is ordered by relay URL, not by router or pick order — the engine
keeps destinations in a map keyed by relay, so the order routers ran in is not the order a reader
sees. A relay named by more than one router, or by the same router across more than one pass,
keeps exactly one `SelectedDestination`, whose `filters()` is the deduplicated union of every
filter any router sent that relay (not a list with repeats, and not insertion order either — the
union is a set, iterated in `Filter`'s own order). `RouteState::revision()` is a `RouteRevision`, a
plain counter (`.get() -> u64`) that increases whenever `destinations` or `finished` actually
changed since the last update; it carries no other meaning.

A route's `destinations` only ever grow: a relay or filter one router adds is never later removed,
even if that router's own answer stops including it. `finished()` does **not** share that
one-way guarantee — it is recomputed from every router's current answer on every pass (see
Multiple passes above), so it can report `true` and later `false` again for the same route if a
router's own completeness regresses (`fava-router-outbox` is a real example: an entry evicted from
its cache goes back to unresolved, and a route naming that pubkey stops being finished until it
resolves again).

Dropping the last `Route`/`Live` handle that retains a route's registration drops that route's
router work (and aborts its background wake task, if it has one); a REQ another route or
subscription still holds open stays open — routing does not own relay connections.

An app normally gets its one shared `Routing` from `Fava::routing()` rather than constructing one
directly with `Routing::new()` (used standalone in this README's examples, and by `Fava` itself).

`Routing::install(routers)` installs the app's routers exactly once; it **panics** if called twice,
or after `Routing::shutdown()`. Install it right after building `Fava`, before opening any route
whose correctness depends on routers being present (routes opened earlier simply stay unrouted
until install runs).

## Shutdown

```rust
use fava_routing::{Destination, RouteRequest, Router, RouterObservation, RouterWork, Routers, Routing};
use nostr::prelude::Filter;

// Never reports finished and never wakes: stands in for a router still mid-discovery.
struct NeverFinishes;
impl Router for NeverFinishes {
    fn open(&self, _: &RouteRequest) -> Box<dyn RouterWork> {
        Box::new(NeverFinishesWork)
    }
}
struct NeverFinishesWork;
impl RouterWork for NeverFinishesWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        RouterObservation { destinations: Vec::new(), finished: false }
    }
}

# #[tokio::main]
# async fn main() {
let routing = Routing::new();
routing.install(Routers::new().with(NeverFinishes));

let route = routing.route(RouteRequest::read([Filter::new()], []));
assert!(!route.snapshot().finished());
let weak = route.downgrade();

// Every synchronous effect — closing routes, stopping new admission — has already happened by
// the time `shutdown()` returns the completion future; nothing here is deferred to polling it.
let completion = routing.shutdown();
assert!(!route.snapshot().finished()); // shutdown freezes the last state; it does not force completion
assert!(weak.upgrade().is_none()); // the retained registration is released when its producer closes,
                                    // regardless of `route` itself still being held and readable

routing.clone().shutdown(); // calling it again (even via a clone, same shared engine) is harmless
drop(routing.clone()); // the completion future does not borrow `Routing`; dropping a handle changes nothing
completion.await; // waits out any router shutdown futures and tracked tasks (none here)

// A route opened after shutdown is not a panic: it comes back closed, empty and unfinished.
let late = routing.route(RouteRequest::read([Filter::new()], []));
# }
```

Calling `Routing::shutdown()` immediately (before its returned future is ever polled) closes every
open route — ending their live updates, though each `Route` handle still reads its frozen last
snapshot — and stops the engine from admitting new router work; the returned future only covers
waiting for routers' own async `shutdown()` completions and routing's own background tasks to
finish, and does not borrow `Routing` (a caller may drop every `Routing` handle immediately after
calling it and still await the completion future). Calling `shutdown()` more than once is
harmless. Dropping the last `Routing` handle without calling `shutdown()` triggers the same
synchronous close effects (routes stop, admission stops) but does not wait for outstanding router
work to finish. `Routing::route()` called after `shutdown()` does not panic — only `install()`
does — it returns a `Route` that is already closed, with empty destinations and `finished: false`
(see the example's `late` route above).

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
