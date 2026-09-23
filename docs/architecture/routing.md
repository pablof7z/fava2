# Routing

Routing picks relays for a routed read or publication. The app lists its routers,
in order, when it builds `Fava`. Each router sees the whole request and what the
routers before it picked, and adds its own picks. `fava-routing` runs that list
and keeps the result; it has no policy of its own and imports no router crate,
Subscriptions or Publications.

```text
Subscriptions: route these filters ---+
Publications:  route this event ------+--> Routing: one Route per request
                                                |
                     ordered pass: router 1, router 2, ... router N
                     each sees the whole request + what earlier ones picked
                                                |
                     Route grows: relays (+ filters for reads)
```

## Listing routers

```rust
use fava_router_fallback::Fallback;
use fava_router_hints::RelayHints;
use fava_router_outbox::Outbox;
use fava_routing::Routers;

let indexer: RelayUrl = "wss://purplepag.es".parse()?;
let fallback: RelayUrl = "wss://nos.lol".parse()?;
let fava = Fava::new(accounts, events, publications).routers(|fava| {
    Routers::new()
        .with(RelayHints::new(fava, []))
        .with(Outbox::new(fava, [indexer]).expect("outbox opens"))
        .with(Fallback::new([fallback]))
});
```

`Fava::routers` calls the closure once with the otherwise complete `Fava` and
installs the list. Routers are ordinary fava code: `Outbox` and `RelayHints` take
`&Fava` and keep the owner handles they use, such as a `fava.subscribe`
snapshot or `fava.relays()`. The app passes no owner to a router, and fava has
no API that exists only for routers. `fava-router-outbox` and
`fava-router-hints` depend on `fava`; `fava` imports no router crate.

A `Fava` built without `.routers(..)` routes nothing. Scoped
`sources.on_relays` still seed explicit subscription work and Publication
destinations. A route opened before the routers are installed,
such as a publication recovered from the store while `Fava` is being built,
stays empty until they are and then fills like any other.

## The contract

```rust
pub trait Router: Send + Sync + 'static {
    /// Starts work for one whole request. Dropping the result stops it.
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork>;
    fn shutdown(&self) -> Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        Box::pin(async {})
    }
}

pub trait RouterWork: Send + Sync {
    /// Picks relays given what the routers before it picked in this pass.
    /// Answers from memory only: no network, no disk, no waiting.
    fn routes(&self, earlier: &[Destination]) -> Vec<Destination>;
    /// Wakes when `routes` may answer differently. `None` never changes.
    fn changes(&self) -> Option<Changes> {
        None
    }
}

pub struct Destination {
    pub relay: RelayUrl,
    pub filters: Vec<Filter>,        // reads: the filters to send on this relay
    pub covers: BTreeSet<PublicKey>, // empty: covers no one specific, included anyway
}
```

`open` may start lookups (Outbox asks indexers about unknown pubkeys there).
`routes` answers at once from what the router already holds. When a router
learns something that could change its answer, its `changes()` fires and the
engine runs another pass.

`RouteRequest` is the request exactly as made:

| Case | Router sees |
| --- | --- |
| `RouteRequest::Read` | `filters()`: every filter, every author, unsplit; `event_references()`: `nevent` context from `Request::event_references` |
| `RouteRequest::Publication` | `author()`, `kind()`, `tags()`, `content()` of the event; `recipients()` are its `p` tags |

The publication request is built from the retained Event, so a route exists
while its signature is still all zero.

`covers` is how routers talk to each other. It names the pubkeys a destination
serves: authors for reads, the author or `p`-tagged recipients for publications.
A destination with empty `covers` is still added to the route but counts as
covering no one.

## The pass

On `Routing::route` and whenever any router's `changes()` fires, the engine runs
one pass for that route:

```rust
let mut earlier = Vec::new();
for work in &route.works {             // the app's order
    earlier.extend(work.routes(&earlier));
}
route.selected.add(earlier);           // relay -> filters; nothing removed
```

The first pass runs inside `Routing::route`, so a new route already holds every
relay the routers knew from memory. Router calls run outside the engine's locks;
a pass overtaken by a newer one is discarded. The engine adds each new relay or
filter to the route and bumps its revision; it never removes one while the route
is held.

That is all the engine does. It does not split requests per author or role, cap
relays, give fallback a role, or treat reads and publications differently. Those
choices belong to routers. The engine does not combine filters either: each
relay shares REQs on its own connection (see
[relays](relays.md#sharing-reqs)).

## Example: Alice replies to Bob

Routers: `Outbox`, then `Fallback([F])`. Outbox has Bob's relay list cached
(read relay `B1`) but not Alice's. Alice publishes a reply with `["p", bob]`.

```text
Routing::route(publication, author=alice, recipients={bob})
  Outbox.open    -> asks indexers once about alice (no cached list)
  pass 1
    Outbox       -> B1 covers {bob}
    Fallback     -> earlier covers {bob}; alice uncovered -> F covers {alice}
  Route: {B1, F}                      Publications targets both at once

indexer returns alice's 10002 (write relay A1)
  Outbox.changes fires -> pass 2
    Outbox       -> A1 covers {alice}, B1 covers {bob}
    Fallback     -> everyone covered -> nothing
  Route: {A1, B1, F}                  F stays; the route only grows
```

The same happens offline: pass 1 needs no network, so the publication is queued
for `B1` and `F` immediately, and `A1` is added when Alice's list arrives.

## Example: ten authors, five known

One read filter names ten authors. Relay lists are cached for alice `{r1, r2}`,
bob `{r1, r3..r10}`, carol `{r1, r5}`, damon `{r5, r9}` and sussie
`{r2, r7, r9}`. Outbox sees the whole filter and picks across all authors:
repeatedly take the relay serving the most authors still short of two relays,
lowest URL on ties.

```text
r1 serves alice, bob, carol   (3; ties r5, r9)
r5 serves bob, carol, damon   (bob and carol now on 2)
r2 serves alice, sussie       (2; ties r9)
r9 serves damon, sussie       (everyone known is on 2)
```

Each relay gets the filter narrowed to the authors it serves, e.g.
`r2: {authors: [alice, sussie], ...}`, with those authors as `covers`. A limited
filter stays whole, because splitting it changes what it returns. Outbox asks the
indexers once about the other five, and `Fallback`, listed last, covers those
five on `F` right away. As their lists arrive, Outbox adds relays for them;
its earlier picks for this request stay.

## Built-in routers

| Router | Picks | `covers` | Lookups | Changes |
| --- | --- | --- | --- | --- |
| `AppRelays::new(relays)` | its relays, with every read filter | none | none | never |
| `RelayHints::new(fava, relays)` | its relays; `nevent` relay hints; `e`/`a` tag relay hints; relays where the common event level saw events named by read `ids` or publication `e` tags | none | a relay-free Fava watch on those ids | when one of those event records changes |
| `Outbox::new(fava, indexers)` | reads: authors' write relays, two per author across all authors; publications: author's write relays and each recipient's read relays | the pubkeys each relay serves | a retained relay-free `watch` over the pubkeys it knows about or is looking up; one shared `subscribe` per still-unknown set, fixed to the indexer relays, routing disabled | when its bounded pubkey-to-relay-list map changes |
| `Fallback::new(relays)` | its relays for pubkeys no earlier destination covers, and for an authorless read filter no earlier destination carries | the uncovered pubkeys | none | never (reruns with the others) |

Order is the app's policy. `Fallback` belongs last: listed first, it would cover
everyone. `AppRelays` and `RelayHints` cover no one, so listing them before
`Fallback` never suppresses it.

### Outbox

`Outbox::new(fava, indexers)` returns `Result<Outbox<P>, SubscribeError>`: it is
an ordinary fava user, built from `FavaHandle<P>` values taken inside the
`Fava::routers` closure, and construction can fail opening its retained
observation. It keeps one bounded map, `PublicKey -> Known::{List(relay list),
NoList}`, 10,000 entries, least recently used evicted. A pubkey absent from the
map has not been looked up. Once a pubkey has an entry, routing reads only the
map for it: no indexer request, no cache read, ever again for that pubkey
while it stays in the map.

Two handles feed the map, both with account cleared and cache enabled so a
hostile app default cannot hide stored or queued metadata or attach a route's
account:

- a neutral handle (`relays: false`) for `held`, the one long-lived
  subscription: kind 10002, authored by every pubkey in the map or currently
  being looked up. It observes the same public `EventRecord` level apps use, so
  a stored accepted list or a queued all-zero-signature kind-10002 publication
  updates the map with no relay work. It is also used for the one in-hand read
  `open` takes before asking any indexer.
- a fixed-indexer handle (`relays: true`, `on_relays` = the configured
  indexers, `routing: false`) for each lookup: one shared `subscribe`, kind
  10002, authored by exactly the pubkeys it covers, asked only of the
  indexers. Routes naming an already-looked-up pubkey join that lookup instead
  of asking again; the last route to drop it releases its REQs. An indexer's
  EOSE records `NoList` for whichever of its pubkeys are still unfound; a list
  that arrives, from any source, always wins.

So a warm start (a store that answers `watch` synchronously) routes cached
pubkeys in the first pass with no indexer request; with a store that does not,
the first route per pubkey per process asks the indexers, and the cached list
joins once the event level answers. A held list's replacement, deletion or
expiry updates the map with no indexer request in any case.

`RelayHints` keeps one local watch created from a `Request` whose ids come from
one live set. As open routes add or remove referenced event ids, it updates that
set; the same relay-free `Subscription` follows it without reopening. Relay
sources come from its current `EventRecord` values.

### Router lookups

A router's own lookups name the relays they use (Outbox's indexers) or use
relay-free public Fava watches (RelayHints and Outbox). Those watches disable
both relay work and routing, so routing cannot recurse. This is a rule the built-in routers follow and their
tests check, not an engine guard.

## What callers see

Subscriptions and Publications read `RouteState::destinations()`:
`SelectedDestination { relay, filters }`. They see no router identities, router
count, coverage, fallback status or reasons. Publications retain the resolved
`routing` fact at admission and store only the relay URLs acquired from the
Route. Adding a custom router changes nothing in either owner.

A subscription keeps its route to itself. Its results list the relays it reads
from, with each relay's EOSE and CLOSED (see [subscriptions](subscriptions.md)).
A publication gives its route exactly when its operation resolved `routing`
true, even when the route currently has no destinations:

```rust
let publication = fava.publish(note)?;
if let Some(route) = publication.route() {
    for destination in route.snapshot().destinations() {
        println!("{}", destination.relay());
    }
}
```

`Route::live()` wakes on each revision.

## Ownership and cleanup

`Routing::route(RouteRequest)` returns a retained `Route`. Dropping its last
handle drops every router's work for it, which releases the lookups that work
opened (Outbox's indexer REQs, RelayHints' Fava watch). A REQ that another
route or app still holds stays open.

`Routing::shutdown` closes every route, drops its routers and awaits their
`shutdown`. `Fava` does not shut down on drop; the app calls `fava.shutdown()`
to release every owner. A `Fava` that is never shut down keeps its store and
connections alive.

## Explicit selection

Scoped `sources.on_relays` supplies explicit URLs. Supplying it defaults
`routing` to false; explicitly setting `routing: true` lets the route add more.
`exclusive_relays` filters admitted event sources only; it does not add,
remove, or intersect publication destinations. A publish needs relay work and
either an explicit relay or routing; otherwise it returns
`PublishError::NoDeliveryPath` before admission. A routed publication may start
with no destination; an unrouted publication may not.

A prospective resolved scope with `exclusive_relays` set and routing enabled is
rejected at `Fava::scoped` or `Fava::apply`, before routing or any operation can
start. A rejected apply changes no shared default. Explicit exclusivity with
omitted routing remains valid because normalization writes routing false;
`on_relays` without exclusivity remains valid with routing enabled.

Each supplied Scope is normalized into ordinary patch values before it is
applied. Clearing `exclusive_relays` later does not undo an earlier derived
`on_relays` value or restore an earlier routing value; the clear itself writes
routing false when routing is omitted. Patch order therefore matters: a later
`on_relays`-only Scope also writes routing false, even after a routing-true
Scope. A caller that wants different `on_relays` and routing values supplies
both desired values explicitly in the same Scope.

## Crate ownership

| Crate | Owns |
|---|---|
| `fava-routing` | Router contract, the installed list, the ordered add-only pass, Route lifetime, `RoutedRead` |
| `fava-router-*` | Router policy and the lookups it opens through fava's public API |
| `fava` | Construction, including `Fava::routers`; composed shutdown |
| `fava-subscriptions` | Each subscription's route and the REQs on its routed relays |
| `fava-publications` | Durable publication destinations and per-relay sends |
| `fava-relay`, `fava-relay-pools` | Connections, shared REQs, EVENT resends, AUTH and what each relay answered |

Not decided here: ranking relays by live relay state, and refreshing relay lists
by age. Both would be router-internal.
