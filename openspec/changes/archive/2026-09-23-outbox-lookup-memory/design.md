## Context

See proposal.md for why. Today, in `crates/fava-router-outbox/src/lib.rs`:

- `Outbox::new` watches every kind 10002 and loads all of it (`:36-47`).
  `Shared::lists()` drains that watch under the one `lists` lock (`:64-73`).
- `Lists` (`:255-318`) is a 1000-entry LRU of parsed `RelayList`s beside
  `cached`, the newest kind-10002 event of every pubkey the cache holds. `cached`
  does three jobs: the newer check, mapping a removed id to its pubkey, and
  parsing on an LRU miss.
- `Outbox::open` opens one REQ per indexer through `Shared::relays`. It holds the
  REQs in `OutboxWork::_lookups` for the route's life (`:76-116`).

The implemented facade now supplies the needed boundary:

- `Fava<P>` is cloneable, owns explicit `shutdown`, and creates a cloneable
  `FavaHandle<P>` with `fava.scoped(Scope)`. A handle snapshots resolved
  defaults and exposes `watch` and `subscribe`; it cannot be scoped again.
- `Scope` is a struct with `account` and `sources` fields. `Sources` has
  `relays`, `on_relays`, `exclusive_relays`, `cache`, and `routing`; clearing an
  inherited account or exclusive relay set uses `Update::set(None)`. There are
  no `Scope::relays(..)` or `Scope::relay_set(..)` builder methods.
- Public query, count, watch, and subscribe observe one current `EventRecord`
  level over accepted Events and retained Publications. A queued publication is
  `Source::Local` and may carry an all-zero signature until signing. Replacement,
  deletion, expiry, and equal-id reduction apply at that level without an
  accepted-versus-queued branch.
- `FavaHandle::watch(Request)` always disables route and relay demand. Its
  resolved cache and exclusive-relay fields still select history and admitted
  sources. `FavaHandle::subscribe(Request)` uses its resolved `relays`,
  `on_relays`, and `routing` fields.
- `watch` and `subscribe` return `Result<Subscription, SubscribeError>`;
  `SubscribeError::Store` is reachable while initial history is opened. Later
  store failures also appear in `Results::error`.
- `LiveFilter::authors`, `Subscription::{next,live}`, `Item`, `Results`, and
  `Value` provide the live-input and notification mechanics. Dropping a
  subscription releases its route and REQs. `Routing::shutdown` drops routers.

## Goals / Non-Goals

**Goals:**
- one map as the router's only knowledge of relay lists;
- held pubkeys never read again;
- each pubkey asked of the indexers at most once while it has an entry;
- `ordered-routers`' warm start kept wherever the cache answers at once;
- memory bounded;
- no hand-rolled change handling;
- the router an ordinary fava user.

**Non-Goals:** refreshing a held list by age; sharing the map; surviving a
restart; adding a lower-level owner-specific observation API.

## Decisions

### 1. The value: `Known`

```rust
/// What the router knows about one pubkey's relay list.
enum Known {
    /// Its newest relay list.
    List(Arc<RelayList>),
    /// Looked up, and no relay list was found.
    NoList,
}
```

The map is `PublicKey → Known`. No entry means not looked up, or evicted, which
means the same thing to routing. A relay list with no write relays stays
`List`. In `routes()`, a helper gives `Option<&RelayList>`, so `NoList` and no
entry both give nothing, and the three states never reach the picking code.
`RelayList` gains its event's id and `created_at`.

### 2. `held`: the one long-lived subscription

`Outbox::new` receives `&Fava<P>` in the `Fava::routers` closure and builds two
public handles because `FavaHandle<P>` intentionally has no nested-scoping API:

- `local: FavaHandle<P>` clears account and exclusive relays and enables cache;
- `indexers: FavaHandle<P>` makes the same neutral choices, enables relay work,
  fixes `on_relays` to the configured indexers, and disables routing.

The scopes use the implemented fields directly:

```rust
let local = fava.scoped(Scope {
    account: Update::set(None),
    sources: Sources {
        exclusive_relays: Update::set(None),
        cache: Some(true),
        ..Sources::default()
    },
})
.expect("the outbox local metadata scope is valid");
let indexers = fava.scoped(Scope {
    account: Update::set(None),
    sources: Sources {
        relays: Some(true),
        on_relays: Some(indexer_urls.clone()),
        exclusive_relays: Update::set(None),
        cache: Some(true),
        routing: Some(false),
    },
})
.expect("the outbox fixed-indexer scope is valid");

local.watch(
    LiveFilter::from(Filter::new().kind(Kind::RelayList)).authors(held_authors.live()),
)
```

The fixed literal scopes are valid by construction; their `ScopeError` may be
named by an invariant `expect`. Opening a subscription is fallible for a
different reason and is never asserted unreachable.

Its authors are every pubkey in the map or being looked up.

- **The public level.** `held` consumes `Item::Event(EventRecord)` from the same
  level as apps. Stored accepted lists and retained queued lists, including an
  all-zero-signature kind 10002, therefore update the same map. The router never
  inspects signature or accepted/queued origin.
- **Cache on.** Cache is explicitly enabled rather than inherited. A hostile
  app default cannot hide stored metadata. Clearing `exclusive_relays` admits
  local queued records and accepted records from any source.
- **Read once.** Growing its authors queries the cache only for the added
  pubkeys, so a held pubkey is never read again. With relays off, it asks
  nothing.
- **Gap-free.** A stored or queued list that enters just before `held` covers a
  pubkey still reaches it through the one-level opening protocol.
- **The only source of removals.** Only `held`'s `Item::Removed` changes the map.
  Removals from a lookup subscription or the in-hand read are ignored: they mean
  only that a short-lived request ended, never that a list went away.

One task reads `held`. `Shared` owns it through its abort handle.

- `Item::Event(record)` for a pubkey in the map or being looked up becomes
  `List`. It replaces a `NoList` or an older `List`, and updates `by_event`.
- `Item::Removed(id)` found in `by_event` removes that entry, so the next route
  looks the pubkey up again.
- **Replacement.** The one event level emits the new current `EventRecord`
  before the old id's removal. The replacement therefore wins first and the
  old id then matches nothing, whether the new list is queued or accepted.
- **Deletion or expiry** removes the entry rather than recording `NoList`: the
  cache no longer showing a list says nothing about the author having one
  elsewhere.

### 3. One subscription per lookup

```rust
struct Lookup {
    pubkeys: BTreeSet<PublicKey>,
    task: AbortHandle,
}
```

- **Fixed authors and relays.** The subscription is kind 10002 authored by exactly
  `pubkeys`, made through `indexers.subscribe(..)`. Its
  request never changes, so each
  `Item::Eose` it yields answers exactly those pubkeys. A shared subscription with
  live authors cannot guarantee that, because `Item::Eose` names only the relay
  (`fava-subscriptions` `:270-271`).
- **Shared by its routes.** `Lists::lookups: BTreeMap<PublicKey, Weak<Lookup>>`
  lets a later route that names a pubkey already being looked up clone that
  lookup's `Arc` instead of asking again. Each route's work holds the `Arc`s it
  needs.
- **Released with its last route.** `Lookup`'s `Drop` does three things: it
  removes its pubkeys from `lookups` when they still point at it, recomputes
  `held_authors`, and aborts its task. Aborting the task drops the subscription,
  which releases its REQs (`:698`). That is `ordered-routers`' "the indexer
  request closes" (`ordered-routers/specs/ordered-routing/spec.md:82-87`).
- **Cache and one-level input.** The fixed handle explicitly enables cache.
  With cache on:
  - accepted lists returned by indexers are stored;
  - stored and queued current matches are visible before relay EOSE;
  - the cost is one bounded cache query for the lookup's few pubkeys. It runs
    before any result for them is loaded, so it is outside Pablo's "not even
    from the cache" for held pubkeys.
- **No account or inherited admission.** The lookup handle explicitly clears
  account and `exclusive_relays`. A lookup is shared by
  routes that may run under different accounts, so it cannot carry one. Indexers
  are public directories. If an indexer asks the lookup's connection to
  authenticate, the app's policy is asked with no account and chooses as it does
  today. If the indexer then refuses the request with CLOSED, nothing is
  recorded. And events read over AUTH as one account are visible to every
  account's observations, so sharing loses nothing. No account reaches an
  indexer because the handle's explicit Scope clears it. Setting `relays =
  true`, `on_relays = indexers`, and `routing = false` prevents hostile defaults
  from disabling the lookup or adding any other relay demand.
- **Its task.** It keeps a `found` set local to the task.
  - `Item::Event(EventRecord)` adds the author to `found` and records `List`
    under the lock, independent of queued or accepted origin.
  - `Item::Eose(_)` from any indexer records `NoList` for each of `pubkeys` that
    has no entry and is not in `found`.
  - `Item::Closed` and `Item::Removed` record nothing.
- **No indexers, no lookup.** With an empty indexer set, `open` creates no lookup
  subscription. Nothing is asked and nothing is recorded.

### 4. `open`: in hand first, then ask

Under the `lists` lock:

1. **Pubkeys with an entry:** nothing to do.
2. **Pubkeys with a live lookup:** clone its `Arc`.
3. **The rest, `U`:**
   - open `local.watch(..)` for kind 10002 authored by `U`;
   - read `live().snapshot()`;
   - record every `EventRecord` list in hand as `List`;
   - drop the subscription.
4. **The pubkeys of `U` still without an entry**, if there are indexers:
   - create one `Lookup` for them through `indexers.subscribe(..)`;
   - register it in `lookups`;
   - spawn its task.
5. **`held_authors`:** recompute it, and call `Value::replace` if it changed.

After releasing the lock, send the notification.

- **Why a separate read and not `held`.** Growing `held`'s live authors cannot
  answer synchronously inside `open`. A fresh public watch is the door that
  returns current one-level matches in hand when their owners answer at once.
- **By store.**
  - With a store that answers at once, stored pubkeys are recorded in step 3 and
    never asked about, so `ordered-routers`' "Warm start … with no indexer
    request" holds.
  - With redb or SQLite nothing is in hand, so step 4 asks the indexers about
    every unknown pubkey, once per pubkey per process. The lookup's own history
    read, or `held`, adds the stored list when the event level answers.
  - The router never asks which kind of store it has: "not in hand" means "ask".
  - For a slow store, the in-hand subscription's cache query still runs after
    the subscription is dropped, because a blocking task cannot be aborted. That
    is wasted work, not wrong state.
- **Opening failure.** `watch` and `subscribe` can return
  `SubscribeError::Store`. A failed in-hand read or lookup records neither
  `List` nor `NoList`; its pubkeys remain absent and a later route retries.
  This is conservative unknown state, not a false known-empty fallback.
- **Subscribing under the router's lock is safe.** No `fava-subscriptions`,
  `fava-events` or `fava-relay` code calls a router while holding a lock of its
  own. Routers are called by the routing engine, and wakes are sent after locks
  are released (`event-ingest-matching` decision 6, "One lock"). Holding the lock
  closes the race in which two routes both start a lookup for the same pubkey.
  With a store that answers at once, the in-hand query runs on this thread and
  blocks `routes()` for its duration. For the memory store that is short.

### 5. Where a wrong or missing entry can still occur

- **A slower indexer after the route is gone.**
  - An indexer's EOSE records `NoList`, even if a second indexer has the list.
  - While the lookup is held, that list arrives and replaces `NoList`.
  - If the last route drops first, the REQ to the second indexer closes, and
    `NoList` stays until eviction, a restart, or any subscription bringing the
    list into fava. A list brought in that way reaches `held`, which covers
    `NoList` entries.
  - This is the price of Pablo's first-EOSE rule. The rule cannot wait for every
    indexer, because an unreachable indexer reconnects forever and never answers
    (`crates/fava-relay/src/relay.rs:217-218`, `:999-1006`).
- **A missing entry after an eviction.** An entry evicted and then looked up
  again at once can go missing:
  - `held` still has a `Removed` queued from shrinking its authors at the
    eviction;
  - if `open` records the pubkey's `List` before that item is read, the item
    removes the fresh entry;
  - removing it recomputes `held_authors`, which can drop the pubkey from `held`
    again, so `held` may never re-read it.
  - **The worst case** is a pubkey with no entry: the next route naming it looks
    it up again. That is one in-hand read with a store that answers at once, or
    one indexer request otherwise. It is never a wrong `NoList`, and never a
    wrong list.
- **No wrong `NoList` from a list in transit.** Every current one-level source
  of a lookup's list — retained publication, stored Event, or that indexer —
  reaches the lookup before its EOSE.

### 6. One lock

The map, `by_use`, `tick`, `by_event` and `lookups` live in `Lists`, under the
existing `lists` mutex. `held_authors` is recomputed under that mutex and
replaced in lock order. Notifications are sent after release.

### 7. Handles, construction, runtime

- **An ordinary fava user.** The router retains public `FavaHandle<P>` values
  and uses their public `watch` and `subscribe` operations. No owner accessor or
  private metadata door is added; `Fava::subscriptions()` stays absent.
- **Type parameters.** The implemented facade is `Fava<P>`, so retaining its
  handles makes the router `Outbox<P>`. There are no former `S` or `C` facade
  parameters to propagate.
- **Release.** `FavaHandle<P>` clones do not own shutdown. Awaiting explicit
  `Fava::shutdown()` stops `Routing`, drops the installed routers and their
  retained handles, and releases held and lookup subscriptions. Merely dropping
  one `Fava` clone is not a shutdown contract.
- **Fallible construction.** `Outbox::new` returns
  `Result<Outbox<P>, SubscribeError>` and propagates failure from the retained
  `held` watch. `SubscribeError::Store` is a current reachable variant; there is
  no `Search` variant. Call sites handle the result before placing the router in
  `Routers`.
- **A runtime is required.** `Subscriptions::subscribe` requires one to spawn its
  network work (`:423`), and there is no silent mode without one.
- **`RouterWork::changes`** returns the changes of a `Value<u64>` that the tasks
  bump whenever the map changes.

### 8. What goes

- **`Lists::cached`.** Its three jobs move elsewhere:
  - the newer check, to the entry's `created_at`;
  - the id-to-pubkey step, to `by_event`;
  - the parse on a miss, to a lookup.
- **The watch** over every kind 10002, its load, and `Shared::lists()` draining
  it.
- **`LIST_CAPACITY`** and its separate LRU.
- **The per-route REQs:** `OutboxWork::_lookups`, the per-route
  `relay(indexer).req(..)`, and `Shared::relays`.

### 9. Bound: 10,000 entries

The map is the router's only memory of relay lists, found or not. It has to span
a follow list of a few thousand pubkeys plus the authors and recipients the app
shows.

- **Size.** An entry is a few hundred bytes, so 10,000 entries is a few
  megabytes, and `held` holds at most as many events again.
- **Eviction** is least recently used. `routes()` touches an entry each time it
  reads it.
- **An evicted pubkey** leaves `held` and is looked up again by the next route
  that names it.

### 10. Abort and shutdown timing

- **A route's drop.**
  - Dropping a route's work drops its `Arc<Lookup>`s.
  - The last one's `Drop` updates `lookups` and `held_authors` synchronously and
    aborts the lookup's task. Abort takes effect at the task's next `.await`.
  - An EOSE the task had already received is still applied, which is right: it
    answers exactly that lookup's pubkeys. An EOSE not yet received is never
    applied.
  - The REQs close when the subscription drops, just after the task stops.
- **Shutdown.** Awaiting `fava.shutdown()` stops `Routing`, which drops the
  routers; dropping the router aborts `held`'s task and releases its handles. A
  task past its last `.await` applies at most one item to a map nobody routes
  from.
- **What depends on timing.** Only release checks do: the indexer request
  closing on a route's drop, and every owner being released after `Fava` is
  shut down. Their tests wait with a bounded timeout. No route's
  answer depends on the timing.

### 11. No expiry

An entry never expires by age. `held` follows every later current list in the
public event level, including queued local and accepted lists. A
`NoList` pubkey that publishes its first list later, with nothing bringing that
list in, waits for eviction or a restart. That is the trade Pablo chose and
marked revisitable.

## Risks / Trade-offs

- [With redb or SQLite, the first route per pubkey per process asks the indexers
  about a cached pubkey.] → Accepted: relays never wait for the cache, it happens
  once per pubkey per process, and the spec says so per store.
- [A slower indexer's list is lost when the route drops after a faster indexer's
  empty EOSE.] → Accepted as the first-EOSE rule's cost (decision 5). Any
  subscription that brings the list in corrects it.
- [An eviction and an immediate re-lookup can leave the pubkey without an
  entry.] → Accepted: the worst case is one extra lookup, never wrong state
  (decision 5).
- [A newly looked-up pubkey can cost up to three bounded cache queries: the
  in-hand read, the lookup, and `held` growing.] → Accepted: none of them repeats
  for a held pubkey.
- [`held` keeps a second copy of each held list.] → Accepted: bounded by the map.
- [With a store that answers at once, the in-hand read runs under the router's
  lock.] → Accepted: it is an in-memory query, and it closes the double-lookup
  race.
- [An indexer that requires AUTH, with a policy that declines, never answers
  lookups.] → Accepted: CLOSED records nothing, and those pubkeys go to the
  routers that follow.

## Migration Plan

1. `Known`, the map, `by_event` and `lookups` in `Lists`. Remove `cached`,
   `LIST_CAPACITY` and the parse on a miss.
2. The router's neutral and fixed-indexer handles, and `held` with its task,
   replacing the all-authors watch.
3. `open` with the in-hand read and `Lookup`s, replacing the per-route REQs and
   `Shared::relays`.
4. Fallible construction at call sites and docs.

Rollback is reverting the change.
