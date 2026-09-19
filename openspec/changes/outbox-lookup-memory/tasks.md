## 1. The map

- [ ] 1.1 In `crates/fava-router-outbox/src/lib.rs`, replace `Lists` with:
  - the one LRU map `PublicKey → Known` (`Known::{List(Arc<RelayList>), NoList}`, 10,000 entries, least recently used evicted);
  - `by_event`;
  - `lookups: BTreeMap<PublicKey, Weak<Lookup>>`.

  Keep all three under the existing `lists` mutex. Give `RelayList` its event id and `created_at`. Add the `routes()` helper returning `Option<&RelayList>`. Delete `Lists::cached`, `LIST_CAPACITY` and the parse from the cache in `find`.

  Verify:
  - `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes with unit tests on `Lists`:
    - a newer list replaces `List` and `NoList`, and an older one changes nothing;
    - removing a held list's id removes its entry, and removing an unknown id changes nothing;
    - eviction removes the least recently used entry and its `by_event` id;
    - a list with no write relays stays `List`.
  - `git grep -nE "cached|LIST_CAPACITY" -- crates/fava-router-outbox/src` is empty.

## 2. Views and `held`

- [ ] 2.1 In `Outbox::new`, create and retain public `FavaHandle<P>` values from
  the `Fava<P>` supplied by the `Fava::routers` closure, and make the router
  `Outbox<P>`. The neutral handle's explicit `Scope` sets
  `account: Update::set(None)`, `sources.cache: Some(true)`, and
  `sources.exclusive_relays: Update::set(None)`. The fixed-indexer handle also
  sets `sources.relays: Some(true)`, `sources.on_relays` to the configured
  indexers, and `sources.routing: Some(false)`. Use `Scope`, `Sources`, and
  `Update` fields; do not plan nonexistent scope builder methods.

  Replace the watch over every kind 10002 with `held`: kind 10002, live authors
  = map ∪ pubkeys being looked up, opened through the neutral handle's
  relay-free `watch`.

  Spawn `held`'s task:
  - `Event` records `List` for a pubkey in the map or being looked up;
  - `Removed` found in `by_event` removes the entry;
  - each map change bumps the `Value<u64>` that `RouterWork::changes` returns.

  `Outbox::new` returns `Result<Self, SubscribeError>` and propagates failure to
  open `held`; do not assert that only a removed Search variant is possible or
  that `SubscribeError::Store` is unreachable.

  Verify:
  - `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes with tests that:
    - a stored or queued relay list for a pubkey no route named creates no entry;
    - a newer stored or queued list replaces a held `List` and a `NoList`, with no indexer request;
    - a held list read from history, then deleted or expired, removes the entry;
    - `held` opens no REQ.
  - `git grep -nF "Filter::new().kind(Kind::RelayList)])" -- crates/fava-router-outbox/src` is empty. Today it matches the author-less watch at `lib.rs:42`.
  - `git grep -n "fn subscriptions" -- crates/fava/src` stays empty.

## 3. `open` and lookups

- [ ] 3.1 In `Outbox::open`, under the `lists` lock:
  1. skip pubkeys with an entry;
  2. join live lookups by cloning their `Arc`;
  3. read the rest in hand through the neutral `FavaHandle<P>::watch`, and
     record the `EventRecord` lists found;
  4. if there are indexers, create one `Lookup` through
     `FavaHandle<P>::subscribe` on the fixed-indexer handle for the pubkeys
     still without an entry. Register it in `lookups` and spawn its task. The
     task handles items this way:
     - `Event(EventRecord)` → `found` and `List`, whether the record is queued
       locally or accepted;
     - `Eose` → `NoList` for its pubkeys with no entry that are not in `found`;
     - `Closed` and `Removed` are ignored;
  5. recompute and replace `held_authors`, notifying after release.

  If the in-hand watch or fixed-indexer subscription returns
  `SubscribeError::Store`, leave the affected pubkeys absent, create no
  `NoList`, and allow a later route to retry; never panic or silently convert
  failure into known-empty state.

  `Lookup`'s `Drop` unregisters, recomputes `held_authors` and aborts its task. Delete `OutboxWork::_lookups`, the per-route `relay(indexer).req(..)` and `Shared::relays`.

  Verify:
  - `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes.
  - `git grep -nE "_lookups|\.req\(\[" -- crates/fava-router-outbox/src` is empty.
- [ ] 3.2 Add tests for the lookup rules. Verify `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes with:
  - **a dropped route keeps what its lookup found:** a later route asks no indexer;
  - **an indexer EOSE with nothing:** `NoList`, and a later route asks nothing;
  - **a slower indexer while the route is held:** the entry becomes the list;
  - **a slower indexer after the route drops:** the entry stays `NoList` until an unrelated subscription brings the list, then becomes `List`;
  - **one unreachable indexer and one EOSE:** `NoList`;
  - **no indexers:** no lookup subscription, nothing asked, nothing recorded;
  - **CLOSED:** nothing recorded;
  - **an indexer asks for authentication:** the policy is asked with no route's account;
  - **the last route dropped before any EOSE:** nothing recorded, the indexer request released within a bounded wait, and the next route looks up again;
  - **two routes opened together for one unknown pubkey:** asked once per indexer;
  - **eviction during a lookup:** never `NoList`;
  - **hostile defaults:** cache disabled, account selected, and exclusive
    relays set on Fava do not hide stored or queued lists, do not attach that
    account, and do not create demand outside the fixed indexers;
  - **queued list:** an all-zero-signature kind-10002 publication replaces a
    held `List` and `NoList` through the same `EventRecord` level before signing
    or accepted-event storage;
  - **store failure after construction:** a failed in-hand watch or lookup
    records neither `List` nor `NoList` and a later route retries.
- [ ] 3.3 Add warm-start tests split by store behaviour:
  - with the memory store, a cached pubkey is in the first answer, with no indexer REQ;
  - with a store that does not answer at once, the indexers are asked once, and the cached relays join when the cache answers.

  Also restate the ten-authors test in both forms. Verify `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes.
- [ ] 3.4 Add tests for re-reads, the bound and a new router:
  - using an event store wrapper that counts queries, a second route naming a held pubkey sends no indexer REQ and adds no cache query;
  - past 10,000 entries, the least recently used pubkeys are looked up again and the most recently used are not;
  - a new `Outbox` with the same indexers looks up a pubkey the previous one had an entry for.

  Verify `tools/cargow nextest run -p fava-router-outbox --locked --offline` passes.
- [ ] 3.5 Confirm the release guarantees, each within a bounded wait:
  - a route dropped during discovery releases its indexer request, while a request shared with another route stays open;
  - with the real `Outbox<P>` installed through `Fava::routers`, `held` live and
    at least one lookup subscription live, awaiting `Fava::shutdown()` releases
    every REQ and relay connection, drops the router and its retained handles,
    and permits the redb event store to reopen;
  - dropping a cloned `FavaHandle<P>` releases no application owner.

  Verify `tools/cargow nextest run -p fava-router-outbox -p fava --locked --offline` passes, including `crates/fava/tests/shutdown_release.rs`.

## 4. Docs

- [ ] 4.1 Rewrite every `Outbox::new` call site and the outbox row/section of
  `docs/architecture/routing.md` plus `crates/fava-router-outbox/README.md` to
  handle `Result<Self, SubscribeError>` and cover:
  - the map;
  - the neutral and fixed-indexer `FavaHandle<P>` values, relay-free `watch`,
    fixed-relay `subscribe`, and no route account;
  - stored and queued kind-10002 `EventRecord`s as equal inputs;
  - the warm-start split by store;
  - the 10,000-entry bound.

  Verify:
  - `git grep -n "every kind 10002" -- docs/architecture/routing.md crates/fava-router-outbox/README.md` is empty;
  - `git grep -n "10,000" -- docs/architecture/routing.md crates/fava-router-outbox/README.md` names both files.

## 5. Verification

- [ ] 5.1 Run the `docs/testing.md` gates on one unchanged tree: workspace nextest, doctests, fmt, clippy with `-D warnings`, build parity and `tools/bazelw test //:all`. Record the tree fingerprint and results in this change's `verification.md`.
