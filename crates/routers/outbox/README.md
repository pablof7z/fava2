# fava-router-outbox

`OutboxRouter` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract this
one implements) that routes reads and publications through authors' selected NIP-65 (kind 10002)
relay lists — the "outbox model".

## Picks

For a **read**, `OutboxRouter` looks at each filter independently — relay picks made for one filter are
not shared with another filter in the same request, even when both name the same pubkeys:

- A filter with `authors` set routes to those authors' **write** relays — "find what they
  published where they publish it".
- A filter with `#p` tags and no `authors` routes to those pubkeys' **read** relays instead —
  "deliver to where they read, since the event names them but isn't necessarily theirs".
  A filter with neither `authors` nor `#p` tags is not `OutboxRouter`'s concern; it contributes no
  destinations for it.
- Either way, picking within a filter is greedy and cumulative across passes: on each pass,
  `OutboxRouter` repeatedly adds whichever remaining candidate relay would newly serve the most
  still-under-two-relays pubkeys, until every pubkey named has two relays or no candidate relay is
  left to add; ties (relays that would newly serve an equal number) break by relay URL,
  lexicographically smallest first. Only pubkeys still short of two relays drive further picks as
  new data arrives.
  The filter sent to each picked relay is narrowed to the pubkeys it actually serves, unless the
  filter has a `limit`, in which case it is sent unnarrowed (a `limit` prunes by recency across the
  combined set, so splitting it by relay would double-count).

For a **publication**, `OutboxRouter` adds:

- The author's own write relays — every one by default, or the first `author_max_write_relays`
  of them, in the selected list's order, when `set_author_max_write_relays` set a limit.
- The `p`-tagged recipients' read relays, under the same two-relays-per-pubkey rule as reads.
- The configured indexer relays, but only when the event's kind is `0`, `3`, or in `10000..=19999`
  — the kinds the outbox model itself treats as discovery data worth indexing, not an app or
  protocol-crate concern `OutboxRouter` is guessing at.

`Destination.covers` is populated for author-based reads and for a publication's author/recipient
relays; it stays empty for `#p`-tagged reads (above) and for the indexer destinations a kind
0/3/1xxxx publication adds (present, not targeted at particular pubkeys).

```rust
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use fava_relay_pools::FavaRelayPools;
# use fava_primitives::RelayUrl;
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
# let later_indexer: RelayUrl = "wss://later-indexer.example".parse()?;
let fava = Fava::new(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    FavaRelayPools::builder(Arc::new(OfflineTransport)),
    [fava_router_outbox::OutboxRouter::build([indexer])],
)?;
let outbox = fava.router::<fava_router_outbox::OutboxRouter>().unwrap();
outbox.set_author_max_write_relays(Some(3));
outbox.add(later_indexer); // indexers can be added at any time after construction
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Indexers

`OutboxRouter::build(indexers)` takes the starting indexers, the relays asked for authors' relay
lists, and returns the `PreparedRouter` that goes in `Fava::new`'s router list. Later `outbox.add(relay)`
adds one and `outbox.relays()` lists them (`Live<BTreeSet<RelayUrl>>`). `OutboxRouter` is cloneable
and clones share one state; `fava.router::<OutboxRouter>()` returns the installed handle.

- `add` wakes every open route: kind-0/3/1xxxx publications gain the new indexer, and every author
  whose lookup is still unresolved is also asked of the new indexer.
- Authors already concluded as "looked up, none found" stay so.
- With no indexers, an unknown author stays unresolved (`finished` false) rather than concluding
  "none found"; the conclusion needs every current indexer to have answered.
- `remove(&relay)` stops asking that indexer: its searches for unresolved authors end, and an
  author every remaining indexer has answered concludes "none found" (with no indexer left the
  author stays unresolved). Open routes keep the relays they already gained; later
  kind-0/3/1xxxx publications do not go to it. `set(relays)` is `add` for each new indexer and
  `remove` for each dropped one. `fava.router::<OutboxRouter>()` returns the installed handle.
- `set_author_max_write_relays(max)` (and `author_max_write_relays()`) changes the publication limit
  at run time. The limit is read on every pass, so a larger one reaches open publication routes and
  a smaller one affects only routes opened later. A new `OutboxRouter` has no limit.

`OutboxRouter` retains, all reachable through one shared handle: the `Fava` handle it was built from (its subscriptions chain their own relay settings, see
below), its LRU cache, and the tasks backing each
pubkey's held subscription. That shared handle has more than one holder: the installed `Router`
itself keeps it alive for as long as `OutboxRouter` stays installed, independent of any particular route;
each currently open route's own work for it holds it too; and so does any outstanding lookup those
routes still reference (below). Only once every one of those holders has released it does an
ordinary `Drop` abort whatever held per-pubkey tasks are still running.

## How it learns relay lists

`OutboxRouter` keeps one bounded cache — an `lru` crate LRU of up to 1,000 entries, each a pubkey mapped
to its selected relay list (`State::List`, decoded from the newest kind 10002 event `OutboxRouter` has
seen for that pubkey) or "looked up, none found" (`State::NoList`), or still `State::Pending`. This
cache belongs to the `OutboxRouter` instance, not to any one route. Recency is driven by routes actually reading an entry (opening a route for a pubkey, or
resolving its list, bumps it); the `finished` check below only peeks at an entry and does not bump
it.

Past 1,000 entries, capacity eviction removes the least-recently-read entries that no open route
names and releases their held subscriptions; entries an open route names stay, so the cache can
exceed 1,000 while a route names more pubkeys than that, and shrinks on the next lookup after the
route closes. A later route naming an evicted pubkey starts a fresh lookup.

The held subscription consumes added/updated events and removed IDs. Removing its current event
marks the entry `NoList` while keeping the subscription open; a later replacement or reappearance
can update it.

A pubkey `OutboxRouter` has not seen before is looked up two ways at once, both through ordinary
subscriptions (`fava.subscribe(..)`):

- A **cache-only, relay-free** subscription (`.use_relays(false)`), held for as long as the pubkey's entry stays in the
  cache, keeps it current from whatever the cache already knows.
- A **fixed-relay, exclusive** subscription per indexer (`.only_on_relays([indexer])`), shared across every pubkey unresolved at
  the moment the lookup started, asks the indexers for the missing kind-10002 events. An indexer
  added later gets the same question for the lookup's pubkeys still pending. The lookup is
  retained only by the routes that triggered it: once every route holding it is dropped, its
  EOSE-waiting tasks are aborted and its indexer subscriptions are released; any of its pubkeys
  still `State::Pending` at that moment are dropped from the cache outright (not marked `NoList`),
  along with their held cache-only subscription. Short of that, once every current indexer's
  demands have reached EOSE, any pubkey still unresolved is marked `State::NoList` — not retried —
  so routing stops waiting on it.

Once an entry is `State::List` or `State::NoList`, further routing for that pubkey reads the cache
directly: no new indexer request, no event-store read. A `RouterObservation::finished` for a
request is true only while every pubkey the request names is currently resolved, whether to a list
or to "none found". `RouterWork::changes()`
wakes whenever the cache's resolved/pending state changes for any pubkey it has heard about — a
route reading `OutboxRouter`'s destinations re-runs its pass then, not on a timer.

```rust
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{
#     BoxFuture, RelayMessage, ClientMessage, Transport, TransportError, TransportSession,
#     TransportConnection,
# };
# use fava::Filter;
# use fava_relay_pools::FavaRelayPools;
# use fava_event_builder::{Draft, EventBuilder};
# use fava_test_support::TestAccount;
# use fava_primitives::{KIND_RELAY_LIST, KIND_TEXT_NOTE, RelayUrl, Tag, Timestamp};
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
# struct Writer(mpsc::UnboundedSender<ClientMessage>);
# impl TransportConnection for Writer {
#     fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
#         let sent = self.0.send(message).is_ok();
#         Box::pin(async move { sent.then_some(()).ok_or_else(|| TransportError::new("dropped")) })
#     }
#     fn close(&self) {}
# }
# #[tokio::main]
# async fn main() {
let (connections, mut pending) = mpsc::unbounded_channel();
let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
let fava = Fava::new(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest-learn")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    FavaRelayPools::builder(Arc::new(TestTransport(connections))),
    [fava_router_outbox::OutboxRouter::build([indexer.clone()])],
)
.unwrap();

let author = TestAccount::new("author");
let subscription = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(author.public_key())).start();

// Stand in for the indexer connection OutboxRouter opened to resolve the unknown author.
let (connected, session) = pending.recv().await.unwrap();
assert_eq!(connected, indexer);
let (writes, mut written) = mpsc::unbounded_channel();
let (incoming, receiver) = mpsc::channel(2);
assert!(
    session
        .send(TransportSession { connection: Arc::new(Writer(writes)), incoming: receiver })
        .is_ok()
);
let ClientMessage::Req { subscription_id, .. } = written.recv().await.unwrap() else {
    panic!("expected a REQ for the author's relay list")
};
let list = EventBuilder::new().kind(KIND_RELAY_LIST)
    .tag(Tag::parse(["r", "wss://alice-writes.example", "write"]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(author.public_key()).unwrap();
let list = author.sign(list).await;
incoming.send(Ok(RelayMessage::Event { subscription_id, event: list })).await.unwrap();

// The router's `changes()` wakes the subscription's route once the list lands, and the
// subscription asks the author's write relay.
let mut requests = subscription.requests();
while !requests
    .snapshot()
    .iter()
    .any(|request| request.relay.url().as_str() == "wss://alice-writes.example")
{
    requests.changed().await.unwrap();
}
# }
```

## Swift

With the `uniffi` feature `outboxRouter(indexers:)` returns the router for `Fava`'s router list.
See [Swift bindings](../../../docs/specs/swift-bindings.md).
