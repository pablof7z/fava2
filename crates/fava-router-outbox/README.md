# fava-router-outbox

`Outbox` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract this
one implements) that routes reads and publications through authors' selected NIP-65 (kind 10002)
relay lists — the "outbox model". It is a caller-facing router: an app installs it alongside
whatever other routers it wants and never calls its methods directly afterward; `fava-routing`
drives it through the `Router` trait.

## Picks

For a **read**, `Outbox` looks at each filter independently:

- A filter with `authors` set routes to those authors' **write** relays — "find what they
  published where they publish it".
- A filter with `#p` tags and no `authors` routes to those pubkeys' **read** relays instead —
  "deliver to where they read, since the event names them but isn't necessarily theirs". A filter
  with neither is not `Outbox`'s concern; it contributes no destinations for it.
- Either way, at most two relays per pubkey are picked (more of a pubkey's relays do not add
  coverage once two already serve it), and a relay already covering a pubkey for one filter is
  preferred for others before picking a fresh one, so one relay commonly serves several pubkeys at
  once. The filter sent to each picked relay is narrowed to the pubkeys it actually serves, unless
  the filter has a `limit`, in which case it is sent unnarrowed (a `limit` prunes by recency across
  the combined set, so splitting it by relay would double-count).

For a **publication**, `Outbox` adds:

- The author's own write relays — every one by default, or the first `author_max_write_relays`
  of them, in the selected list's order, when `OutboxConfig::author_max_write_relays` is set. This
  cap applies to publications only; it does not narrow or limit the read rule above.
- The `p`-tagged recipients' read relays, under the same two-relays-per-pubkey rule as reads.
- The configured indexer relays, but only when the event's kind is `0`, `3`, or in `10000..=19999`
  — the kinds the outbox model itself treats as discovery data worth indexing, not an app or
  protocol-crate concern `Outbox` is guessing at.

`Destination.covers` names the pubkeys a relay was picked for on reads and on the recipient/author
side of publications; the indexer destinations added for kind 0/3/1xxxx publications cover nobody
in particular (present, not targeted).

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
#     None,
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

`Outbox::new` takes a `&Fava` and moves into `Routers::with` like any other `Router`; a caller has
no handle to it after `install` — its relay-list knowledge is reachable only through the routes it
then serves, never by inspecting the `Outbox` value directly (there is none to keep). Installing
two `Outbox`es is unusual but not prevented by this crate: each keeps its own independent cache.

## How it learns relay lists

`Outbox` keeps one bounded cache — an `lru` crate LRU of up to 1,000 entries, each a pubkey mapped
to its selected relay list (`State::List`, decoded from the newest kind 10002 event `Outbox` has
seen for that pubkey) or "looked up, none found" (`State::NoList`), or still `State::Pending`. This
cache belongs to the `Outbox` instance, not to any one route: every route this router serves reads
and feeds the same cache, so a relay list resolved for one route's routing is already known to the
next.

A pubkey `Outbox` has not seen before is looked up two ways at once, both through ordinary scoped
subscriptions (`fava.scoped`) — `Outbox` opens no relay connection and sends no REQ of its own
outside that mechanism:

- A **cache-only, relay-free** subscription, held for as long as the pubkey stays in the cache,
  keeps the entry current from whatever the cache already knows (including a list that was
  authored after this `Outbox` started, since `fava-events` feeds every admitted record back to
  every open observation).
- A **fixed-relay, exclusive** subscription against the configured indexers, shared across every
  pubkey currently unresolved at once, asks the indexers for the missing kind-10002 events. Once
  the shared subscription's demands all reach EOSE, any pubkey still unresolved is marked
  `State::NoList` — not retried — so routing stops waiting on it.

Once an entry is `State::List` or `State::NoList`, further routing for that pubkey reads the cache
directly: no new indexer request, no cache read. A `RouterObservation::finished` for a request is
true once every pubkey the request names has left `State::Pending`, whether resolved to a list or
to "none found". `RouterWork::changes()` wakes whenever the cache's resolved/pending state changes
for any pubkey it has heard about — a route reading `Outbox`'s destinations re-runs its pass then,
not on a timer.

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
    None,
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
        .send(TransportSession { writer: Arc::new(Writer(writes)), incoming: receiver, completion: Box::pin(async {}) })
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

`Outbox` installs itself into a plain `Router`: it carries no retained handle, no inspection API,
and no error type of its own — a resolution failure for a pubkey (no relay list ever found) is
`State::NoList`, a fact the route's eventual `finished()` and destinations already reflect, not a
`Result` this crate returns. It decodes NIP-65 relay-list events it is given through the ordinary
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
[routing](../../docs/specs/routing.md) for the built-in router table this crate's row belongs to,
and the worked multi-router example beside it.
