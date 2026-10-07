# fava-router-outbox

`Outbox` routes from NIP-65 relay lists: reads to authors' write relays (or,
for a read with no authors, its `#p` pubkeys' read relays), publications to the
author's write relays, each `p`-tagged recipient's read relays (two per
recipient) and, for kinds 0, 3 and 1xxxx, the indexers.

```rust,no_run
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::RelayUrl;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let publication_store = JsonPublicationStore::new("publications");
# let indexer: RelayUrl = "wss://indexer.example".parse()?;
# let fallback: RelayUrl = "wss://fallback.example".parse()?;
let fava = Fava::builder(Stores { event_cache, publication_store })
    .build()?
    .routers(|fava| {
        fava_routing::Routers::new()
            .with(fava_router_outbox::Outbox::new(fava, [indexer]).expect("outbox opens"))
            .with(fava_router_fallback::Fallback::new([fallback]))
    });
# Ok(())
# }
```

- `Outbox::new` is an ordinary fava user: it builds two `FavaHandle` views
  inside the `Fava::routers` closure and returns
  `Result<Outbox, EventStoreError>`, since opening its retained observation
  can fail.
- It keeps one bounded map, pubkey to its relay list or to "looked up, none
  found", 1,000 entries in an `lru` cache, least recently used evicted. Once a pubkey has an
  entry, routing reads only the map for it: no indexer request, no cache read.
- A neutral, relay-free handle drives `held`, one long-lived kind-10002
  subscription authored by every pubkey the map knows about or is looking up.
  It observes the same public `EventRecord` level apps use, so a stored
  accepted list or a queued all-zero-signature kind-10002 publication updates
  the map with no relay work. It consumes the event level's selection without
  comparing event timestamps or choosing a winner. The same handle does one in-hand
  read before any indexer is asked.
- A fixed-indexer handle, relay work enabled and routing disabled, drives each
  lookup: one shared `subscribe`, kind 10002, authored by exactly the pubkeys
  it still has no entry for, asked only of the configured indexers. Routes
  naming an already-looked-up pubkey join that lookup instead of asking again;
  the last route to drop it releases its REQs. An indexer's EOSE records
  "none" for whichever of its pubkeys are still unfound; a list that arrives
  from any source replaces it through the held observation. The lookup tracks
  which pubkeys were found and completion; it does not also write relay lists.
- For a read it considers all authors (or `#p` pubkeys) together. It keeps
  taking the relay that serves the most of them still short of two relays, and
  sends each relay the filter narrowed to the pubkeys it serves. A filter with
  a `limit` stays whole. A publication's recipients go through the same picker.
  Earlier picks for a request stay.
- Each routing observation returns the destinations available now and discovery
  completion from one read of the map. There is no separately retained completion
  flag. Known destinations are usable while other pubkeys' lookups are still pending.

Indexers are asked about relay lists, and receive publications of kinds 0, 3
and 10000-19999.
