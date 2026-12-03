# Data Model: Strict Bottom-Up Runtime DAG (`RouterContext` & `AuthContext`)

This feature establishes a strict bottom-up runtime DAG (Option B: `RouterContext` and `AuthContext` in `fava`, unrouted `FavaSubscriptions`, build-time `FavaRelayPoolsBuilder::auth_policies`, zero new crates, zero `WeakFava`) with zero changes to `fava-routing`'s wire and trait contracts (`Router`, `RouterWork`, `RouteRequest`, `Destination`, `RouterObservation`, `RouteState`).

## Strict Bottom-Up Runtime DAG

```text
Layer 0: EventCache, PublicationStore, EncryptionStore, Transport, session/current_pubkey Values
Layer 1: FavaEvents (-> EventCache), FavaObservations (-> FavaEvents)
Layer 2: AuthContext -> AuthenticationPolicy (AcceptUserRelays -> FavaObservations, Live<Option<Session>>)
Layer 3: FavaRelayPools (-> Transport, EventInput -> FavaEvents, immutable Arc<[Arc<dyn AuthenticationPolicy>]>)
Layer 4: FavaSubscriptions (-> relay_for -> FavaRelayPools, settled -> FavaEvents; NO FavaRouting)
Layer 5: RouterContext (-> FavaEvents, FavaObservations, FavaRelayPools, FavaSubscriptions, Live<Option<Session>>)
         -> Routers (OutboxRouter -> RouterContext; future RelayHints -> FavaEvents)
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

Field constraints:
- `FavaSubscriptions`: MUST NOT store a `FavaRouting` field.
- `FavaSubscriptionsBuilder.recent_check_capacity`: `NonZeroUsize`, defaults to `DEFAULT_RECENT_CHECK_CAPACITY`.
- `subscribe_with` refilter task `routing`: `Option<FavaRouting>`, MUST be `None` for `subscribe_unrouted` and for `subscribe` whenever `!input.scope.uses_routers()`.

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

Field constraints:
- `FavaRelayPoolsBuilder.auth_policies`: defaults to empty `Arc::from([])`; set once via `auth_policies(...)`.
- `Inner.auth_policies`: immutable `Arc<[Arc<dyn AuthenticationPolicy>]>` (no `Mutex`); `FavaRelayPools::install_auth_policies` is deleted.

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
    pub(crate) fn new(
        events: FavaEvents,
        observations: FavaObservations,
        session: Live<Option<Session>>,
    ) -> Self;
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

Field constraints:
- `AuthContext.session`: read-only `Live<Option<Session>>` (never `Value<Option<Session>>`).
- `AcceptUserRelays.observations` & `AcceptUserRelays.session`: stored directly from `AuthContext` with zero `Weak<Inner>`.

### `RouterContext`, `PreparedRouter`, `SubscribeOps`, and `PublishOps` (`crates/fava/src/lib.rs`)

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

Field constraints:
- `RouterContext.session`: read-only `Live<Option<Session>>` (never `Value<Option<Session>>`).
- `SubscribeOps.routing`: `Some(FavaRouting)` when constructed by `Fava::subscribe`; `None` when constructed by `RouterContext::subscribe`.
- `SubscribeOps.session` & `PublishOps.session`: read-only `Live<Option<Session>>` (never `Value<Option<Session>>`).
- `Fava`: remains `pub struct Fava { inner: Arc<Inner> }` with zero `WeakFava`.

## `fava-router-outbox`

### `Shared` (`crates/routers/outbox/src/lib.rs`)

```rust
struct Shared {
    ctx: RouterContext, // replaces `fava: Fava`
    indexers: Value<BTreeSet<RelayUrl>>,
    author_max_write_relays: Mutex<Option<usize>>,
    capacity: usize,
    entries: Mutex<LruCache<PublicKey, Entry>>,
    changes: Value<u64>,
}
```

Field constraints:
- `Shared.ctx`: `RouterContext` (never `Fava` or `WeakFava`), so `OutboxRouter` retains only Layer 1–4 owners and never holds `Fava` or `FavaRouting`.
