# Data Model: Outbox Router Correctness and Routing Hygiene

This plan establishes a strict bottom-up runtime DAG (Option B: `RouterContext` and `AuthContext` in `fava`, unrouted `FavaSubscriptions`, build-time `FavaRelayPoolsBuilder::auth_policies`, zero new crates, zero `WeakFava`) while keeping `fava-routing`'s wire and trait contracts (`Router`, `RouterWork`, `RouteRequest`, `Destination`, `RouterObservation`, `RouteState`) unchanged.

## Strict Bottom-Up Runtime DAG

```text
Layer 0: EventCache, PublicationStore, EncryptionStore, Transport, session/current_pubkey Values
Layer 1: FavaEvents (-> EventCache), FavaObservations (-> FavaEvents)
Layer 2: AuthContext -> AuthenticationPolicy (AcceptUserRelays -> FavaObservations, Live<Option<Session>>)
Layer 3: FavaRelayPools (-> Transport, EventInput -> FavaEvents, immutable Arc<[Arc<dyn AuthenticationPolicy>]>)
Layer 4: FavaSubscriptions (-> relay_for -> FavaRelayPools, settled -> FavaEvents; NO FavaRouting)
Layer 5: RouterContext (-> FavaEvents, FavaObservations, FavaRelayPools, FavaSubscriptions, Live<Option<Session>>)
         -> Routers (OutboxRouter -> RouterContext; RelayHints -> FavaEvents)
Layer 6: FavaRouting (-> Routers)
Layer 7: FavaPublications (-> PublicationStore, callbacks -> FavaEvents, relay_for -> FavaRelayPools, FavaRouting)
Layer 8: Fava (-> Arc<Inner> holding Layers 1–7)
```

Every strong `Arc` edge points strictly downward.

## `fava-subscriptions`

### `FavaSubscriptions` and `FavaSubscriptionsBuilder` (`crates/fava-subscriptions/src/lib.rs`)

```rust
#[derive(Clone)]
pub struct FavaSubscriptions {
    relay_for: Arc<RelayFor>,
    settled: EventSettledCallback,
    checks: Arc<Checks>,
}

#[must_use = "a subscription owner is not created until `.build()`"]
pub struct FavaSubscriptionsBuilder {
    relay_for: Arc<RelayFor>,
    settled: EventSettledCallback,
    recent_check_capacity: NonZeroUsize,
}

impl FavaSubscriptions {
    pub fn builder(
        relay_for: Arc<RelayFor>,
        settled: EventSettledCallback,
    ) -> FavaSubscriptionsBuilder;

    /// App subscriptions: uses `routing` only when `input.scope.uses_routers()`.
    pub fn subscribe(&self, input: SubscribeInput, routing: &FavaRouting) -> RelayRequests {
        let routing = input.scope.uses_routers().then(|| routing.clone());
        self.subscribe_with(input, routing)
    }

    /// Router and unrouted subscriptions: never invokes or retains `FavaRouting`.
    pub fn subscribe_unrouted(&self, input: SubscribeInput) -> RelayRequests {
        self.subscribe_with(input, None)
    }

    fn subscribe_with(
        &self,
        input: SubscribeInput,
        routing: Option<FavaRouting>,
    ) -> RelayRequests;
}
```

## `fava-relay-pools`

### `FavaRelayPoolsBuilder` and `FavaRelayPools` (`crates/fava-relay-pools/src/lib.rs`)

```rust
struct Inner {
    transport: Arc<dyn Transport>,
    input: EventInput,
    req_debounce: Duration,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>, // immutable; Mutex removed
    by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>,
    relays: Value<Arc<[Relay]>>,
}

#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct FavaRelayPoolsBuilder {
    transport: Arc<dyn Transport>,
    req_debounce: Duration,
    auth_policies: Arc<[Arc<dyn AuthenticationPolicy>]>,
}

impl FavaRelayPoolsBuilder {
    #[must_use]
    pub fn auth_policies(
        mut self,
        policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>,
    ) -> Self;

    pub fn build(self, input: EventInput) -> FavaRelayPools;
}
```

`FavaRelayPools::install_auth_policies` is deleted.

## `fava`

### `AuthContext`, `PreparedAuthPolicy`, and `AcceptUserRelays` (`crates/fava/src/auth.rs`)

```rust
#[derive(Clone)]
pub struct AuthContext {
    events: FavaEvents,
    observations: FavaObservations,
    session: Live<Option<Session>>,
}

impl AuthContext {
    pub fn events(&self) -> FavaEvents;
    pub fn observations(&self) -> FavaObservations;
    pub fn session(&self) -> Live<Option<Session>>;
}

type BuildPolicy = Arc<dyn Fn(&AuthContext) -> Arc<dyn AuthenticationPolicy> + Send + Sync>;

impl PreparedAuthPolicy {
    pub fn new<P: AuthenticationPolicy>(
        build: impl Fn(&AuthContext) -> P + Send + Sync + 'static,
    ) -> Self;
}

pub struct AcceptUserRelays {
    observations: FavaObservations,
    session: Live<Option<Session>>,
}
```

`AcceptUserRelays` holds `observations` and read-only `session` directly with zero `Weak<Inner>`.

### `RouterContext`, `PreparedRouter`, and `SubscribeOps` / `PublishOps` (`crates/fava/src/lib.rs`)

```rust
#[derive(Clone)]
pub struct RouterContext {
    events: FavaEvents,
    observations: FavaObservations,
    pool: FavaRelayPools,
    subscriptions: FavaSubscriptions,
    session: Live<Option<Session>>,
}

impl RouterContext {
    pub fn events(&self) -> FavaEvents;
    pub fn observations(&self) -> FavaObservations;
    pub fn pool(&self) -> FavaRelayPools;
    pub fn session(&self) -> Live<Option<Session>>;
    /// Reuses `fava::SubscribeBuilder` with `routing: None`.
    pub fn subscribe(&self, filters: impl Into<Vec<Filter>>) -> SubscribeBuilder;
}

type Build = Arc<dyn Fn(&RouterContext, Routers) -> Routers + Send + Sync>;

impl PreparedRouter {
    pub fn new<R: Router>(build: impl Fn(&RouterContext) -> R + Send + Sync + 'static) -> Self;
}

#[derive(Clone)]
struct SubscribeOps {
    subscriptions: FavaSubscriptions,
    observations: FavaObservations,
    routing: Option<FavaRouting>, // Some(...) from Fava::subscribe; None from RouterContext::subscribe
    session: Live<Option<Session>>,
}

#[derive(Clone)]
struct PublishOps {
    publications: FavaPublications,
    session: Live<Option<Session>>,
}
```

`Fava` remains `pub struct Fava { inner: Arc<Inner> }` (already consolidated in `7d420545`) with no `WeakFava`.

## `fava-routing`

### `recipients` (`crates/fava-routing/src/lib.rs`)

No new types. Behavioral contract of `pub fn recipients(event: &Event) -> BTreeSet<PublicKey>` (`docs/specs/routing.md` A36–A38):

| Condition | Result |
|---|---|
| `event.kind == KIND_CONTACT_LIST` (`3`) or `10_000..=19_999` | Empty `BTreeSet` |
| `event.kind == KIND_COMMENT` (`1111`) | Distinct valid hex pubkeys from lowercase `"p"` and uppercase `"P"` tags combined (empty if count `>= 5`, i.e., `> 4`) |
| Any other kind | Distinct valid hex pubkeys from lowercase `"p"` tags only (empty if count `>= 5`, i.e., `> 4`) |

Constant: `const MAX_INBOX_RECIPIENTS: usize = 4;` (events with `len() > MAX_INBOX_RECIPIENTS`, i.e., `>= 5` distinct valid recipients, return an empty `BTreeSet`).

## `fava-router-outbox`

### `Shared`, `Entry`, `RoutePins`, and `Searches` (`crates/routers/outbox/src/lib.rs`)

```rust
struct Shared {
    ctx: RouterContext,
    indexers: Value<BTreeSet<RelayUrl>>,
    author_max_write_relays: Mutex<Option<usize>>,
    capacity: usize,
    entries: Mutex<LruCache<PublicKey, Entry>>,
    changes: Value<u64>,
}

struct Entry {
    state: State,
    held: Option<AbortHandle>,
    lookup: Weak<Lookup>,
    /// Number of currently open `OutboxWork` instances referencing this key.
    active_routes: usize,
}

/// Decrements `Entry::active_routes` for every key a route opened when the route drops.
struct RoutePins {
    shared: Arc<Shared>,
    keys: BTreeSet<PublicKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum IndexerAnswer {
    Eose,
    Closed,
}

#[derive(Default)]
struct Searches {
    subscriptions: Vec<(RelayUrl, Subscription)>,
    answers: BTreeMap<RelayUrl, IndexerAnswer>,
    concluded: bool,
}
```

### State Transitions for `Entry` and `Lookup`

| Trigger | `Entry.state` | `Entry.active_routes` | `Searches.answers` / `concluded` | `RouterObservation.finished` for key |
|---|---|---|---|---|
| `open_for`: cache hit in `entries` | Unchanged | `+1` | If `Pending` and prior `lookup` is `concluded` (`CLOSED`), start fresh `Lookup` | `true` if `List`/`NoList`, else `lookup.is_concluded()` |
| `open_for`: unknown key, local cache backfill finds kind `10002` | `List(Arc<RelayList>)` | `1` | No `Lookup` created for this key | `true` |
| `open_for`: unknown key, local cache miss | `Pending` | `1` | Shared `Lookup` created; `concluded = false` | `false` |
| Indexer sends `EOSE` | Unchanged until all indexers answer; then `Pending -> NoList` if all answered `Eose` | Unchanged | `answers.insert(relay, Eose)` | `true` once every current indexer answered |
| Indexer sends `CLOSED` | Remains `Pending` (never written as `NoList`) | Unchanged | `answers.entry(relay).or_insert(Closed)`; `concluded = true` once all current indexers answered | `true` for current route once `concluded == true` |
| `OutboxRouter::add(new_indexer)` while `Pending` | `Pending` | Unchanged | `concluded = false`; searches `new_indexer` | `false` until `new_indexer` answers |
| `OutboxWork` drops (`RoutePins::drop`) | Unchanged (`peek_mut`) | `-1` | Unchanged | N/A |
| `Lookup::drop` (last route holding lookup drops) | If still `Pending` and `active_routes == 0` (and no newer lookup replaced it), pop entry and abort `held` | `0` | Drops indexer subscriptions | N/A |
| `evict_unused` | Evicts LRU entries only when `active_routes == 0 && lookup.strong_count() == 0` | `0` | N/A | N/A |

### `RelayList::parse`

Order-preserving deduplication of `read: Vec<RelayUrl>` and `write: Vec<RelayUrl>` using `RelayUrl`'s normalized `PartialEq` before `writes(list, maximum)` slices `.take(maximum)`.

## `fava-router-fallback`

No new data structures. Read-filter classification in `FallbackWork::routes` (`crates/routers/fallback/src/lib.rs:107-131`):

1. `filter.authors` is `Some(authors)` -> subtract `covered`, narrow `authors = Some(remaining)` (even when `filter.limit.is_some()`), emit `covers: remaining`.
2. `filter.authors` is `None` and `#p` (`SingleLetterTag::LOWERCASE_P`) parses to a non-empty `BTreeSet<PublicKey>` -> subtract `covered`, narrow `#p` to `remaining` hex keys (even when `filter.limit.is_some()`), emit `covers: remaining`.
3. Otherwise -> emit whole `filter` with `covers: BTreeSet::new()` only if no `earlier` destination already carries `filter`.
