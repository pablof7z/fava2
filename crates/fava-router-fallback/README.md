# fava-router-fallback

`Fallback` is a `fava_routing::Router` (see that crate for the `Router`/`RouterWork` contract) that
covers whoever earlier routers in the same pass left uncovered. It is not a special role the engine
knows about — it is an ordinary router written entirely against `fava-routing`'s public `Router`
boundary, using `earlier`'s `covers` the same way any other router could. Install it **last** in
the app's router list; its only behavior depends on what the routers before it already picked in
that same pass.

## What it picks

```rust
# use std::sync::Arc;
# use fava::Fava;
# use fava_publications_store_json::JsonPublicationStore;
# use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
# use fava_routing::{RouteRequest, Routers};
# use nostr::prelude::{EventBuilder, FinalizeEvent, Filter, Keys, Kind, RelayUrl, Tag};
# struct OfflineTransport;
# impl Transport for OfflineTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
#     fn document(&self, _: RelayUrl) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("offline doctest")) })
#     }
# }
# let fava = Fava::new(
#     JsonPublicationStore::new(std::env::temp_dir().join("fava-router-fallback-doctest")),
#     None,
#     Arc::new(OfflineTransport),
# )?;
let fallback: RelayUrl = "wss://fallback.example".parse()?;
fava.routing().install(
    Routers::new().with(fava_router_fallback::Fallback::new([fallback.clone()])),
);

// Reads with `authors`: every author no earlier destination's `covers` already names.
let keys = Keys::generate();
let route = fava.routing().route(RouteRequest::read(
    [Filter::new().kind(Kind::TextNote).author(keys.public_key())],
    [],
));
assert_eq!(route.snapshot().destinations()[0].relay(), &fallback);
assert!(route.snapshot().finished()); // Fallback never waits on anything

// Publications: the author and every `p`-tagged recipient, same uncovered-only rule.
let recipient = Keys::generate();
let publication = EventBuilder::new(Kind::TextNote, "hi")
    .tag(Tag::parse(["p", &recipient.public_key().to_hex()]).unwrap())
    .finalize(&keys)
    .unwrap();
let route = fava.routing().route(RouteRequest::publication(publication));
assert_eq!(route.snapshot().destinations()[0].relay(), &fallback);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Reading `FallbackWork::routes`'s own two cases (`fava-router-fallback`'s only `RouterWork`
implementation, not part of its public API) plainly:

- A **read filter naming `authors`**: `Fallback` picks its relays only for the authors not already
  in `covered` (every pubkey any earlier destination's `covers` named), sending each of its relays
  that narrowed filter — unless the filter has a `limit`, in which case it sends the filter
  unnarrowed, same reasoning as `fava-router-outbox`'s own `limit` handling.
- A **read filter with no `authors`** (an authorless filter, e.g. a tag-only or kind-only search):
  `Fallback` includes it, exactly as given, only if no earlier destination's own `filters` already
  carries that exact filter. It covers nobody specific for it (`covers` stays empty) — there is no
  author set to subtract from.
- A **publication**: `Fallback` picks its relays for the author and every `p`-tagged recipient not
  already in `covered`, with no filters (publications are not filtered reads).

`Fallback` always reports `finished: true` — it answers once from the `earlier` it is handed and
the fixed relay set it was built with; it has nothing further to learn, so it starts no lookups,
makes no connections, and never wakes the route on its own. Because `RouterWork::changes()` is not
overridden, it defaults to `None`: a later pass (triggered by some other router's own wake) will
still include `Fallback` and reflect whatever is newly covered by then — "a relay added once stays
until the route is dropped" (routes only grow) holds for `Fallback`'s own picks exactly as it does
for every other router.

## Scope

`Fallback` carries no cache, no configuration beyond its relay set, and no error type: every answer
it gives is a synchronous function of its fixed relays and the `earlier` destinations it's handed,
so there is nothing in it that can fail. It has no built-in understanding of NIP-65, indexers, or
any other discovery mechanism — pair it with a discovery router like `fava-router-outbox`, listed
before it, if the app wants destinations found before `Fallback` has to cover the gap.

## API

```text
impl Fallback {
    fn new(relays: impl IntoIterator<Item = RelayUrl>) -> Self
}
impl Router for Fallback { .. } // see fava-routing's README for the trait itself; no shutdown override
```

`fava-router-fallback` re-exports nothing; an external crate names `Routers`/`Router`/`RouteRequest`
from `fava-routing` on its own to install and route against it. See
[routing](../../docs/specs/routing.md) for the built-in router table `Fallback`'s row belongs to,
including the worked example of it running alongside `Outbox`.
