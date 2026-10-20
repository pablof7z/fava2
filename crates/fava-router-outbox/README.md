# fava-router-outbox

`Outbox` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract this
one implements) that routes reads and publications through authors' selected NIP-65 (kind 10002)
relay lists — the "outbox model". It is a caller-facing router: an app installs it alongside
whatever other routers it wants and never calls its methods directly afterward; `fava-routing`
drives it through the `Router` trait.

## Picks

For a **read**, `Outbox` looks at each filter independently — relay picks made for one filter are
not shared with another filter in the same request, even when both name the same pubkeys:

- A filter with `authors` set routes to those authors' **write** relays — "find what they
  published where they publish it". `Destination.covers` here names the authors that relay was
  picked for.
- A filter with `#p` tags and no `authors` routes to those pubkeys' **read** relays instead —
  "deliver to where they read, since the event names them but isn't necessarily theirs". These
  destinations always carry an **empty** `covers` — only author-based picks populate it — so a
  router listed after `Outbox` (`fava-router-fallback`, for instance) still sees these pubkeys as
  uncovered and may add its own relays for them too, unless something else already carries the
  whole, unnarrowed filter (see that crate's README for exactly when that does and doesn't happen).
  A filter with neither `authors` nor `#p` tags is not `Outbox`'s concern; it contributes no
  destinations for it.
- Either way, picking within a filter is greedy and cumulative across passes: on each pass,
  `Outbox` repeatedly adds whichever remaining candidate relay would newly serve the most
  still-under-two-relays pubkeys, until every pubkey named has two relays or no candidate relay is
  left to add; ties (relays that would newly serve an equal number) break by relay URL,
  lexicographically smallest first. A relay a previous pass already picked is never reconsidered or
  dropped later — only pubkeys still short of two relays drive further picks as new data arrives.
  The filter sent to each picked relay is narrowed to the pubkeys it actually serves, unless the
  filter has a `limit`, in which case it is sent unnarrowed (a `limit` prunes by recency across the
  combined set, so splitting it by relay would double-count).

For a **publication**, `Outbox` adds:

- The author's own write relays — every one by default, or the first `author_max_write_relays`
  of them, in the selected list's order, when `OutboxConfig::author_max_write_relays` is set. This
  cap applies to publications only; it does not narrow or limit the read rule above.
- The `p`-tagged recipients' read relays, under the same two-relays-per-pubkey rule as reads.
- The configured indexer relays, but only when the event's kind is `0`, `3`, or in `10000..=19999`
  — the kinds the outbox model itself treats as discovery data worth indexing, not an app or
  protocol-crate concern `Outbox` is guessing at.

`Destination.covers` is populated for author-based reads and for a publication's author/recipient
relays; it stays empty for `#p`-tagged reads (above) and for the indexer destinations a kind
0/3/1xxxx publication adds (present, not targeted at particular pubkeys).

```rust
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use nostr::prelude::RelayUrl;
# use std::sync::Arc;
# struct OfflineTransport;
# impl Transport for OfflineTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
# }
# let indexer: RelayUrl = "wss://indexer.example".parse()?;
# let fava = Fava::new(
#     JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest")),
#     Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
#     Arc::new(OfflineTransport),
# )?;
let routing = fava.routing();
routing.install(
    fava_routing::Routers::new().with(
        fava_router_outbox::Outbox::new(
            &fava,
            [indexer],
            fava_router_outbox::OutboxConfig {
                author_max_write_relays: Some(3),
            },
        ),
    ),
);
# Ok::<(), Box<dyn std::error::Error>>(())
```

`Outbox::new` takes a `&Fava` and moves into `Routers::with` like any other `Router`; the caller
keeps no `Outbox` value to inspect or call directly after `install` — its relay-list knowledge is
reachable only through the routes it then serves. `Outbox` itself retains plenty internally,
though, all reachable through one shared handle: two `fava.scoped` handles (one relay-free/cache-
only, one against the fixed indexers — see below), its LRU cache, and the tasks backing each
pubkey's held subscription. That shared handle has more than one holder: the installed `Router`
itself keeps it alive for as long as `Outbox` stays installed, independent of any particular route;
each currently open route's own work for it holds it too; and so does any outstanding lookup those
routes still reference (below). Only once every one of those holders has released it does an
ordinary `Drop` abort whatever held per-pubkey tasks are still running. Installing two `Outbox`es
is unusual but not prevented by this crate: each keeps its own independent cache.

## How it learns relay lists

`Outbox` keeps one bounded cache — an `lru` crate LRU of up to 1,000 entries, each a pubkey mapped
to its selected relay list (`State::List`, decoded from the newest kind 10002 event `Outbox` has
seen for that pubkey) or "looked up, none found" (`State::NoList`), or still `State::Pending`. This
cache belongs to the `Outbox` instance, not to any one route: every route this router serves reads
and feeds the same cache, so a relay list resolved for one route's routing is already known to the
next. Recency is driven by routes actually reading an entry (opening a route for a pubkey, or
resolving its list, bumps it); the `finished` check below only peeks at an entry and does not bump
it.

A resolved entry leaves the cache one of two ways, both with the same consequence — a later route
naming that pubkey finds it unknown again and starts a fresh lookup, exactly as if `Outbox` had
never seen it:

- **Capacity eviction**: once the cache is full, the least-recently-read entry is evicted to make
  room for a newly looked-up pubkey, aborting that entry's held cache-only subscription (below) and
  dropping the fact entirely.
- **The held list disappearing**: the same held cache-only subscription keeps watching its
  pubkey's kind-10002 record after resolving it; the moment that record is no longer present at the
  event level, the entry is popped outright and its held subscription aborted — noticed as it
  happens, not on any schedule.

A pubkey `Outbox` has not seen before is looked up two ways at once, both through ordinary scoped
subscriptions (`fava.scoped`) — `Outbox` opens no relay connection and sends no REQ of its own
outside that mechanism:

- A **cache-only, relay-free** subscription, held for as long as the pubkey's entry stays in the
  cache, keeps it current from whatever the cache already knows (including a list that was
  authored after this `Outbox` started, since `fava-events` feeds every admitted record back to
  every open observation).
- A **fixed-relay, exclusive** subscription against the configured indexers, shared across every
  pubkey unresolved at the moment the lookup started, asks the indexers for the missing kind-10002
  events. This shared lookup is retained only by the routes that triggered it: once every route
  holding it is dropped, its EOSE-waiting task is aborted and its shared indexer subscription is
  released; any of its pubkeys still `State::Pending` at that moment are dropped from the cache
  outright (not marked `NoList`), along with their held cache-only subscription — an abandoned
  lookup doesn't linger. A pubkey that had already resolved by then is unaffected and stays cached.
  Short of that, once the shared subscription's demands all reach EOSE, any pubkey still unresolved
  is marked `State::NoList` — not retried — so routing stops waiting on it.

Once an entry is `State::List` or `State::NoList`, further routing for that pubkey reads the cache
directly: no new indexer request, no event-store read — until it leaves the cache (either way,
above), at which point it is unresolved again. A `RouterObservation::finished` for a request is
true only while every pubkey the request names is currently resolved, whether to a list or to
"none found"; because either removal path can return a resolved pubkey to unresolved, a route
depending on `Outbox` can see `finished()` regress from `true` back to `false`, not just progress
forward (see `fava-routing`'s own README on
`finished` for why that's true of every route, not an `Outbox` quirk). `RouterWork::changes()`
wakes whenever the cache's resolved/pending state changes for any pubkey it has heard about — a
route reading `Outbox`'s destinations re-runs its pass then, not on a timer.

```rust
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{
#     BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
#     TransportWriter,
# };
# use fava_routing::{RouteRequest, Routers};
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Kind, Keys, RelayUrl, Tag, Timestamp};
# use std::sync::Arc;
# use tokio::sync::{mpsc, oneshot};
# #[derive(Clone)]
# struct TestTransport(mpsc::UnboundedSender<(RelayUrl, oneshot::Sender<TransportSession>)>);
# impl Transport for TestTransport {
#     fn connect(&self, relay: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         let (sender, receiver) = oneshot::channel();
#         self.0.send((relay, sender)).unwrap();
#         Box::pin(async move { receiver.await.map_err(|_| TransportError::new("dropped")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("no document")) })
#     }
# }
# struct Writer(mpsc::UnboundedSender<OutboundFrame>);
# impl TransportWriter for Writer {
#     fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(frame).is_ok();
#         Box::pin(async move { sent.then_some(()).ok_or_else(|| TransportError::new("dropped")) })
#     }
# }
# #[tokio::main]
# async fn main() {
let (connections, mut pending) = mpsc::unbounded_channel();
let fava = Fava::new(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest-learn")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    Arc::new(TestTransport(connections)),
)
.unwrap();
let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
let routing = fava.routing();
routing.install(Routers::new().with(fava_router_outbox::Outbox::new(
    &fava,
    [indexer.clone()],
    fava_router_outbox::OutboxConfig::default(),
)));

let author = Keys::generate();
let route = routing.route(RouteRequest::read(
    [Filter::new().author(author.public_key())],
    [],
));
assert!(!route.snapshot().finished()); // unresolved: still looking the author up

// Stand in for the indexer connection Outbox opened to resolve the unknown author.
let (connected, session) = pending.recv().await.unwrap();
assert_eq!(connected, indexer);
let (writes, mut written) = mpsc::unbounded_channel();
let (incoming, receiver) = mpsc::channel(2);
assert!(
    session
        .send(TransportSession { writer: Arc::new(Writer(writes)), incoming: receiver })
        .is_ok()
);
let OutboundFrame::Req { subscription_id, .. } = written.recv().await.unwrap() else {
    panic!("expected a REQ for the author's relay list")
};
let list = EventBuilder::new(Kind::RelayList, "")
    .tag(Tag::parse(["r", "wss://alice-writes.example", "write"]).unwrap())
    .custom_created_at(Timestamp::from_secs(1))
    .finalize(&author)
    .unwrap();
incoming.send(Ok(InboundFrame::Event { subscription_id, event: list })).await.unwrap();

let mut live = route.live();
while live.snapshot().destinations().is_empty() {
    live.changed().await.unwrap(); // RouterWork::changes() wakes once the list lands
}
assert_eq!(live.snapshot().destinations()[0].relay().as_str(), "wss://alice-writes.example");
assert!(live.snapshot().finished());
# }
```

## Scope

`Outbox` installs itself into a plain `Router` and exposes nothing beyond that trait to a caller —
no inspection API, and no error type of its own — a resolution failure for a pubkey (no relay list
ever found) is `State::NoList`, a fact the route's eventual `finished()` and destinations reflect,
not a `Result` this crate returns. It decodes NIP-65 relay-list events it is given through the ordinary
subscription mechanism; it does not verify, fetch outside that mechanism, or replace a relay list
by any means other than a newer kind-10002 event superseding the old one at the event-store level
(ordinary kind replacement, not `Outbox`'s own rule).

## API

```text
struct OutboxConfig { author_max_write_relays: Option<usize> } // Default, Clone, Copy, Debug, Eq, PartialEq

impl Outbox {
    fn new(fava: &Fava, indexers: impl IntoIterator<Item = RelayUrl>, config: OutboxConfig) -> Self
}
impl Router for Outbox { .. } // see fava-routing's README for the trait itself
```

`fava-router-outbox` re-exports nothing; an external crate names `Fava` from `fava`, and
`Routers`/`Router` from `fava-routing`, on its own to install it. See
[fava-routing](../../docs/specs/routing.md) for the built-in router table this crate's row belongs to,
and the worked multi-router example beside it.
