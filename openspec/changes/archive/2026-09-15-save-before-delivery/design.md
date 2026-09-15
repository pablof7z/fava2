## Context

- **`event-cache-stores`** brings indexed memory, redb and SQLite stores. Each store's `save(&[Delivery])` applies the Nostr rules on the store's clock and records sources. The coordinate and `a`-tag reading fix lands in that change too.
- **`relay-subscription-sharing`** lands before this change and deletes `fava-relay`'s `seen_on`, so `fava-relay` only accepts events. A REQ yields no events: every event reaches consumers through `fava-events`.
- **`fava-events` on master** keeps its own snapshot contract, rules, clock and lock (`crates/fava-events/src/lib.rs:357-378`, `:607-694`, `:1037-1050`, `:1494-1792`). Its clock only serves `Publications`' `created_at` (`crates/fava-publications/src/lib.rs:1352`).
- **Precedent for newest per coordinate.** `fava-subscriptions` already shows one winner per coordinate when unsigned publications are involved (`overlay`, `crates/fava-subscriptions/src/lib.rs:644-694`). This change adds the same for stored events in `Core`.
- **The pad** `fava2/fava-events-crate-relationships` shows the resulting public interfaces of every related crate.

## Goals / Non-Goals

**Goals:**
- `fava-events` decides at arrival what to ingest and streams it, holding no event bodies, no clock and no lock.
- Remove everything that existed only to carry the old snapshot or clock.

**Non-Goals:**
- `event-ingest-matching`'s multiplexing work.
- Relay REQ handling.
- Scopes.
- Expiry removals.

## Decisions

### 1. Store contract

```rust
fn has_event_id(&self, id: &EventId) -> Result<bool, Self::Error>;   // added; exact
```

- **`has_event_id`:** each store answers from a bounded LRU of recently seen id → expiration in front of its id lookup. It answers for visible events only: an LRU hit still checks the event's expiration against the store's clock. Saving adds an id to the LRU; replacing or deleting an event takes its id out.
- **Unchanged:** `save`, `query` and `count`.
- **Old implementations go:** the old `fava_events::EventStore` implementations and redb's `events-state` table are deleted, and the `cache` modules become the crate roots.

### 2. `fava-events`

```rust
pub struct Events<S: EventStore>;                                  // Clone
impl<S: EventStore> Events<S> {
    pub fn new(store: S) -> Self;
    pub fn accept(&self, delivery: Delivery) -> Result<(), AcceptError<S::Error>>;
    pub fn watch(&self, filters: Vec<Filter>) -> Result<(Watch, Vec<EventRecord>), S::Error>;
    pub fn shutdown(&self);                                         // later accepts return Closed; watches close
}
pub enum AcceptError<E> { BadId, BadSignature, Closed, Store(E) }
pub enum Change { Added(EventRecord), Removed(EventId) }
impl Watch { pub fn drain(&self) -> Vec<Change>; pub fn live(&self) -> Live<u64>; }   // dropping it unregisters
```

Pseudocode:

```text
accept(Delivery { event: e, source }):
  closed → Err(Closed)
  ephemeral:  recent.contains(e.id) → Ok; verify; recent.insert(e.id); stream Added(e) → Ok
  store.has_event_id(e.id) → store.save([delivery]) → Ok                 // copy: store records the source
  if let Some(c) = coordinate(e):                                        // fava-event-model
      best = versions.get(c) or best of store.query(best_version(c)); versions.keep_newer(c, best)
      best is e or orders before e → Ok                                  // ignored: not verified, not saved
      verify; store.save([delivery]); versions.keep_newer(c, e); stream Added(e); stream Removed(best.id) if best
  else if e.kind == 5:
      verify
      targets = store.query({ids: e-tags}) authored by e.pubkey
              + for each address in e's a-tags authored by e.pubkey: its versions with created_at <= e.created_at
      store.save([delivery]); stream Added(e); stream Removed(t) for each target
  else: verify; store.save([delivery]); stream Added(e)
```

- **`best_version(c)`:**
  - replaceable kind: `{authors:[c.author], kinds:[c.kind]}`;
  - addressable with an identifier: `{authors, kinds, #d:[identifier]}`;
  - addressable with an empty identifier: `{authors, kinds}`;
  - in every case the best of the results whose `coordinate` equals `c`.
- **`versions`:** a bounded LRU from coordinate to `(created_at, id)`, used only to skip events that are not newer. It is not a source of truth. A stale or evicted entry costs either a store query, or letting an older version through, which the store refuses and the subscription drops.
- **Replacements:**
  - `Added(e)` goes to watches whose filters match `e`.
  - `Removed(best.id)` goes to watches whose filters could match the old version on what `fava-events` knows of it: `ids`, `kinds`, `authors`, `since`, `until` and `#d`. Other tag conditions count as matching, because the old body isn't held. So a replaced version also leaves a watch that the new version no longer matches.
  - Consumers keep the newest version per coordinate and ignore ids they don't hold, so the order in which events arrive does not matter.
- **Deletions:**
  - targets are found before the save, because the save removes them;
  - `Removed(t)` is streamed only to watches whose filters match the target, whose body the query returned.
- **`recent`:** a bounded LRU of ephemeral ids.
- **Streaming:** `Added(EventRecord::new(e, [source]))` goes to each watch whose filters match `e`. Nothing waits on a consumer.

### 3. Watches

- **Opening:** `watch(filters)` registers the filters, queries the store, and returns the watch with those matches. Changes streamed during the query queue on the watch, and consumers apply them by id.
- **Holdings:** a watch keeps only its filters and its undrained changes.
- **New filters:** a consumer whose filters change opens a new watch and replaces its results.

### 4. Callers

- **`fava-relay`:**
  - `Cache for Events<S>` accepts `Delivery { event, source: Source::Relay(url) }`, and maps `AcceptError::{BadId, BadSignature}` to `EventAcceptance::Invalid` and the rest to `Failed`.
  - `RelayContext::with_events<S>(transport, events)` and `with_events_and_authentication<S>(transport, events, policy, accounts)` lose the clock parameter.
- **`fava-subscriptions`:**
  - `Subscriptions::new<S>(events: Events<S>)`.
  - `Core` takes the opening matches as its stored results, opens a new watch when the applied request changes, inserts `Added` by id, and removes `Removed` ids.
  - `stored` keeps only the newest version per coordinate, through a coordinate→id map. An older `Added` is dropped; a newer one evicts the old id. The shown diff then yields `Item::Removed` for the evicted version, as the main spec's "A result is replaced" requires. Deleting the newest version leaves nothing to fall back to. `overlay` is unchanged.
  - `Removed` also clears that coordinate's entry.
  - An ephemeral `Added` goes straight to `next()` readers as `Item::Event`. It is not kept in `stored`, and `flat_map` ignores it.
  - `Match::Signed` carries the `EventRecord`, so `Match::sources()` gives the sources the store recorded; an unsigned match has none.
- **`fava-publications`:**
  - `Publications<P, S>::new(store, accounts, events) -> Result<Self, StoreFailure>`; `with_clock` is removed.
  - `created_at` is stamped with `Timestamp::now()`.
  - It accepts signed publications as `Delivery { source: Source::Local }` and drops `events.subscribe_changes()`.
  - `AcceptedEventReference::from_record` reads `Source::Relay` URLs from `sources()`.
- **`fava`:**
  - `Fava<P, S>`, `ActingAs<'_, P, S>`, `WriteAt<'_, P, S>`.
  - `Fava::new(accounts, events, publications)` and `with_transport_and_authentication(accounts, events, publications, transport, policy)`.
  - `Fava::accept` and `Fava::events()` are removed. Routers read events only through `fava.subscribe`.
  - `Fava<P, S>` is `Clone`, so a router keeps the `Fava` it is built with and calls `fava.subscribe` like any app code. Dropping a `Fava` no longer shuts it down, since a router's clone would keep it alive: the app calls `fava.shutdown()`, which drops the routers.
- **`fava-router-outbox`:**
  - `Outbox<S>` holds `fava.subscribe(Request::new([Filter::new().kind(Kind::RelayList)]).only_from(empty))`, which consults no router.
  - Routing builds author→list once per `live()` snapshot, parsing each `Match`'s tags (unsigned lists included), and caches parsed lists by event id, only for the ids in the current snapshot. `Lists::cache`, `Lists::uncache` and `Lists::cached` are deleted, and routing wakes on `live().changes()`.
- **`fava-router-hints`:** `RelayHints<P, S>` keeps a clone of its `Fava`. When a request references ids, `open` calls `fava.subscribe(Request::new([Filter::new().ids(ids)]).only_from(empty))` and keeps `flat_map` of each match's `Source::Relay` URLs in its work. Routes are the configured and named relays plus that set, and wake when the set changes.
- **`fava-follows` and `fava-simple-groups`:** their functions take `&Fava<P, S>`.

## Risks / Trade-offs

- **[Accepted gap: an event arrives after its deletion was stored]** → The store refuses it. `fava-events` still streams it when no newer version is known, which is always the case for a regular event.
- **[Accepted gap: a deletion and its target accepted at the same instant]** → An observer can receive the removal before the target, and keep showing it until the subscription reopens.
- **[Accepted gap: an event that arrives already expired]** → It is streamed, because `fava-events` has no clock. The store does not keep it. If it is a newer version, open subscriptions also lose the version the store still keeps, until they reopen.
- **[Accepted gap: an event expires while observed]** → It is not reported as removed. Later openings don't include it.
- **[Two copies of a new ephemeral event arrive at the same instant]** → Both can be streamed.
- **[`versions` holds a version the store no longer keeps (deleted, or refused as expired)]** → Older versions of that coordinate are skipped until the entry is evicted.
- **[Accepted gap: a copy's event disappears between `has_event_id` and `save`]** → The copy is saved without verification. A forged body under that id could win its coordinate.
- **[An open route's hints miss relays that send a copy later]** → Copies are not streamed. The store records the copy's relay, and the next route that opens sees it.
