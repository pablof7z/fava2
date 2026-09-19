## Why

`Outbox::open` asks every indexer about every pubkey whose relay list is not
cached, on every route (`crates/fava-router-outbox/src/lib.rs:76-100`). A pubkey
that has no kind 10002 to find is looked up again on every read and every
publication, forever. For a pubkey that does have one, the router keeps the
newest kind-10002 event of every pubkey the cache holds, unbounded
(`Lists::cached`, `:260`), fed by a watch over all kind 10002 (`:36-47`). It
parses from that map again whenever its 1000-entry LRU misses (`Lists::find`,
`:295-303`). It also hand-rolls what a subscription does: raw indexer REQs held
per route (`:114`) and a watch drained by hand (`:64-73`).

Pablo (Sep 14): *"outbox lookup memory should be an LRU map of pubkey<>relays,
where a pubkey that EOSEs with no result gets an empty array or something like
that indicating the known empty value -- ie. we don't just record the "we know
there's nothing for this pubkey", we record all results so we don't need to
constantly retrieve 10002, not even from the cache, when we've already loaded a
result for that pubkey."*

The one-event-level and scoped-Fava work is now implemented. This change builds
on the public `EventRecord` level used by apps and routers: stored accepted
events and retained queued publications participate in the same observation.

## What Changes

Outbox keeps bounded relay-list memory from the same neutral public
`EventRecord` level apps use, including queued and accepted lists, while only
fixed indexer lookups create relay demand.

- **The memory.** The outbox router keeps one LRU map from pubkey to
  `Known::List` (its relay list) or `Known::NoList` (looked up, none found). A
  pubkey absent from the map has not been looked up. Once a pubkey has an entry,
  routing reads only the map for it: no indexer request and no cache read.
- **An ordinary fava user.** The router keeps public `FavaHandle<P>`s made in
  the `Fava::routers` closure. Their explicit `Scope` enables cache history and
  clears account and exclusive-relay admission, so hostile app defaults cannot
  hide metadata or attach a route's account.
- **`held`**: one long-lived subscription to kind 10002 of every pubkey in the
  map or being looked up, opened through the neutral handle's relay-free
  `watch`. It asks no relay, consults no router, and observes the same current
  `EventRecord` level as app code.
  - Growing its authors reads the cache only for the added pubkeys.
  - It holds every held list, so it hears that list's replacement, deletion and
    expiry.
  - It is the only subscription whose removals change the map.
- **One subscription per lookup, with a fixed author set**, through `subscribe`
  on a handle whose explicit source fields enable relay work, disable routing,
  and set `on_relays` to the fixed indexers.
  - It asks only the indexers, is never routed, observes stored and queued lists
    through the public level, and carries no route's account.
  - The routes that need a lookup share it. Dropping the last of them drops the
    subscription and releases its REQs.
  - With no indexers, no lookup subscription is created.
- **Known-empty.** When an indexer sends EOSE for a lookup, each of its pubkeys
  that has no entry and received no list during the lookup is recorded
  `NoList`.
  - CLOSED records nothing.
  - A pubkey that received a list during its lookup is never recorded `NoList`
    by that lookup, even if its entry was evicted.
  - A route dropping never removes an entry its lookup found.
- **Warm start, by store.**
  - With a store that answers at once, `open` takes the cached lists for the
    unknown pubkeys in hand and asks the indexers only about the rest. A cached
    pubkey gets no indexer request.
  - With a store that does not answer at once (redb, SQLite), relays never wait
    for the cache. The first route naming a pubkey in a process may ask the
    indexers about it, and its cached list joins the route when the cache
    answers. That happens once per pubkey per process.
- **Removed:**
  - `Lists::cached`;
  - the watch over every kind 10002 and its startup load;
  - `Lists::find`'s parse from the cache on a miss;
  - `LIST_CAPACITY` and its separate LRU;
  - the per-route indexer `Req`s (`OutboxWork::_lookups`);
  - `Shared::relays`.
- **Bound:** 10,000 entries, least recently used evicted. An evicted pubkey is
  looked up again by the next route that names it.
- **No new lower-level door:** no new crate, store, primitive, owner-specific
  accessor, or shared "recent checks" facility. The router implementation is in
  `fava-router-outbox`; call sites and docs also adapt to fallible construction.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `ordered-routing`: the outbox router picks relays from its own bounded map of
  what it knows about each pubkey's relays, instead of every cached relay list.
  It asks the indexers only about pubkeys it has no entry for and the cache did
  not answer in hand. The capability is introduced by the completed, not yet
  archived `ordered-routers` change, which archives before this one.

## Impact

- **Crates:** `fava-router-outbox`, plus callers that construct the router.
  - `Outbox` becomes `Outbox<P>` because it retains `FavaHandle<P>` values; the
    current facade is `Fava<P>` and has no former store/clock type parameters.
  - `Outbox::new` returns `Result<Self, SubscribeError>` so failure to open the
    retained observation is reported instead of asserted unreachable. Router
    assembly examples and tests handle that result explicitly.
  - `Outbox::indexers` and the `Router` contract are untouched.
- **Uses the implemented public facade:** `Fava<P>`, `FavaHandle<P>`,
  `Scope { account, sources: Sources { .. } }`, `Update`, `watch`, `subscribe`,
  `EventRecord`, `LiveFilter`, `Subscription`, `Item`, `Results` and
  `SubscribeError`. `Scope` configuration is through fields, not nonexistent
  `relays(..)` or `relay_set(..)` methods.
- **Observation:** queued all-zero-signature kind-10002 publications and
  accepted kind-10002 events update the same memory through the same public
  level. No private metadata observation path is introduced.
- **Docs:** the outbox rows and passages in `docs/architecture/routing.md`
  (`:174`, `:181-194`) and `crates/fava-router-outbox/README.md`.
- **Behavior:**
  - A pubkey is asked of the indexers at most once while it stays in the map.
  - Held pubkeys are never read again.
  - The router's memory is bounded.
  - With a store that does not answer at once, the first route per pubkey per
    process may ask the indexers about a cached pubkey.
