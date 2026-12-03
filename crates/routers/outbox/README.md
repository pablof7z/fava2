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
  pubkeys that still have fewer than two currently valid picked relays, until every pubkey named
  has two relays from its current candidate list or no candidate relay is left to add; ties
  (relays that would newly serve an equal number) break by relay URL, lexicographically smallest
  first. Counting only relays still present in a pubkey's current candidate list means a live
  kind-10002 replacement adds newly declared relays on open routes while keeping previously picked
  relays (routes only grow).
  The filter sent to each picked relay is narrowed to the pubkeys it actually serves, unless the
  filter has a `limit`, in which case it is sent unnarrowed (a `limit` prunes by recency across the
  combined set, so splitting it by relay would double-count).

For a **publication**, `OutboxRouter` adds:

- The author's own write relays — every one by default, or the first `author_max_write_relays`
  of them, in the selected list's first-seen order after deduplicating normalized `r`-tag relay
  URLs, when `set_author_max_write_relays` set a limit.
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
# use fava_relay_pools::FavaRelayPools;
# use fava_primitives::RelayUrl;
# use fava_transport_mock::MockTransport;
# use std::sync::Arc;
# let indexer: RelayUrl = "wss://indexer.example".parse()?;
# let later_indexer: RelayUrl = "wss://later-indexer.example".parse()?;
let fava = Fava::builder(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    FavaRelayPools::builder(Arc::new(MockTransport::new())),
)
.routers([fava_router_outbox::OutboxRouter::builder([indexer]).author_max_write_relays(Some(3)).build()])
.build()?;
let outbox = fava.router::<fava_router_outbox::OutboxRouter>().unwrap();
outbox.add(later_indexer); // indexers can be added at any time after construction
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Indexers

`OutboxRouter::builder(indexers)` takes the starting indexers, the relays asked for authors' relay
lists, optionally chains `.author_max_write_relays(max)`, and `.build()` returns the
`PreparedRouter` that goes in `FavaBuilder::routers`. Later `outbox.add(relay)`
adds one and `outbox.relays()` lists them (`Live<BTreeSet<RelayUrl>>`). `OutboxRouter` is cloneable
and clones share one state; `fava.router::<OutboxRouter>()` returns the installed handle.

- `add` wakes every open route: kind-0/3/1xxxx publications gain the new indexer, and every author
  still `State::Pending` (including lookups that previously concluded via `CLOSED`) is asked of the
  new indexer too.
- Authors already concluded as "looked up, none found" (`State::NoList` via `EOSE`) stay so.
- With no indexers, an unknown author stays unresolved (`finished` false) rather than concluding
  "none found"; the conclusion needs every current indexer to have answered.
- `remove(&relay)` stops asking that indexer: its searches for unresolved authors end, and an
  author every remaining indexer has answered with `EOSE` concludes `State::NoList` (with no
  indexer left the author stays unresolved; if any remaining indexer answered `CLOSED`, the route
  finishes without caching `State::NoList`). Open routes keep the relays they already gained; later
  kind-0/3/1xxxx publications do not go to it. `set(relays)` is `add` for each new indexer and
  `remove` for each dropped one. `fava.router::<OutboxRouter>()` returns the installed handle.
- `set_author_max_write_relays(max)` (and `author_max_write_relays()`) changes the publication limit
  at run time. The limit is read on every pass, so a larger one reaches open publication routes and
  a smaller one affects only routes opened later. A new `OutboxRouter` has no limit.

`OutboxRouter` retains, all reachable through one shared handle: the `RouterContext` it was built from (lower-layer owners strictly below `FavaRouting`, so dropping `Fava` breaks no cycle and releases `OutboxRouter` synchronously), its LRU cache, and the tasks backing each
pubkey's held subscription. That shared handle has more than one holder: the installed `Router`
itself keeps it alive for as long as `OutboxRouter` stays installed, independent of any particular route;
each currently open route's own work for it holds it too; and so does any outstanding lookup those
routes still reference (below). Once `Fava` (and any open route/handle) drops, an ordinary `Drop`
aborts every held per-pubkey task and releases all lower layers cleanly.

## How it learns relay lists

`OutboxRouter` keeps one bounded cache — an `lru` crate LRU of up to 1,000 entries, each a pubkey mapped
to its selected relay list (`State::List`, decoded from the newest kind 10002 event `OutboxRouter` has
seen for that pubkey) or "looked up, none found" (`State::NoList`), or still `State::Pending`. This
cache belongs to the `OutboxRouter` instance, not to any one route. Recency is driven by routes actually reading an entry (opening a route for a pubkey, or
resolving its list, bumps it); the `finished` check below only peeks at an entry and does not bump
it.

Past 1,000 entries, capacity eviction removes the least-recently-read entries that have neither an
open route pinning them nor a live indexer lookup, and aborts their held subscriptions. Every open
route pins every pubkey it names via an active-route count (released on route drop without
perturbing LRU recency), so entries an open route names stay even after an earlier lookup drops —
the cache can exceed 1,000 while open routes name more pubkeys than that, and shrinks on the next
route open once those routes close. A later route naming an evicted pubkey starts a fresh lookup.

The held subscription consumes added/updated events and removed IDs. Removing its current event
marks the entry `NoList` while keeping the subscription open; a later replacement or reappearance
can update it.

A pubkey `OutboxRouter` has not seen before is resolved cache-first through unrouted subscriptions
(`ctx.subscribe(..)` via `RouterContext`), without holding the cache mutex across `.start()`:

- First, a **cache-only, relay-free** subscription (`.use_relays(false)`), held for as long as the
  pubkey's entry stays in the cache, drains synchronous local cache backfill and keeps the entry
  current from whatever the cache learns. Pubkeys already in the local cache resolve immediately
  with zero indexer `REQ`s.
- Only for pubkeys still `State::Pending` after local cache backfill, a **fixed-relay, exclusive**
  subscription per indexer (`.only_on_relays([indexer])`), shared across every pubkey still
  unresolved at that moment, asks the indexers for the missing kind-10002 events. An indexer added
  later gets the same question for the lookup's pubkeys still pending. The lookup is retained only
  by the routes that triggered it: once every route holding it drops, its indexer subscriptions are
  released and any of its pubkeys still `State::Pending` with no remaining open routes or newer
  lookup are popped from the cache along with their held cache-only subscription.
- Once every current indexer has answered with `EOSE`, any pubkey still unresolved is marked
  `State::NoList` — not retried — so routing stops waiting on it. If an indexer instead answers
  with `CLOSED`, the active route still transitions to `finished == true` once every current
  indexer has answered, but `State::NoList` is not cached: the pubkey remains `State::Pending` so
  a later route (even while the earlier route remains open) or a newly added indexer retries it.

Once an entry is `State::List` or `State::NoList`, further routing for that pubkey reads the cache
directly: no new indexer request, no event-store read. A `RouterObservation::finished` for a
request is true while every pubkey the request names is `State::List`, `State::NoList`, or covered
by a lookup for that route whose indexers have all answered (including `CLOSED`).
`RouterWork::changes()` wakes whenever the cache's resolved/pending state or lookup conclusion
changes — a route reading `OutboxRouter`'s destinations re-runs its pass then, not on a timer.

```rust
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava::Filter;
# use fava_relay_pools::FavaRelayPools;
# use fava_event_builder::{Draft, EventBuilder};
# use fava_test_support::TestAccount;
# use fava_transport_mock::MockTransport;
# use fava_primitives::{KIND_RELAY_LIST, KIND_TEXT_NOTE, RelayUrl, Tag, Timestamp};
# use std::sync::Arc;
# #[tokio::main]
# async fn main() {
let transport = MockTransport::new();
let indexer: RelayUrl = "wss://indexer.example".parse().unwrap();
let author = TestAccount::new("author");

// The indexer holds the author's relay list.
let list = EventBuilder::new().kind(KIND_RELAY_LIST)
    .tag(Tag::parse(["r", "wss://alice-writes.example", "write"]).unwrap())
    .created_at(Timestamp::from_secs(1))
    .finalize(author.public_key()).unwrap();
transport.relay(&indexer).store([author.sign(list).await]);

let fava = Fava::builder(
    JsonPublicationStore::new(std::env::temp_dir().join("fava-router-outbox-doctest-learn")),
    Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
    FavaRelayPools::builder(Arc::new(transport.clone())),
)
.routers([fava_router_outbox::OutboxRouter::builder([indexer.clone()]).build()])
.build()
.unwrap();

// Subscribing to an unknown author makes OutboxRouter ask the indexer for the author's relay list.
let subscription = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(author.public_key())).start();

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

With the `uniffi` feature `OutboxRouterBuilder(indexers:)` (with `.authorMaxWriteRelays(max:)` and
`.build()`) returns the router for `FavaBuilder`'s router list.
See [Swift bindings](../../../docs/specs/swift-bindings.md).
