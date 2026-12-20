# Contract: Object & Router Builders

**Crates**: `fava`, `fava-subscriptions`, `fava-relay`, `fava-relay-pools`, `fava-router-outbox`, `fava-router-fallback`
**Feature**: `015-builder-and-lazy-api-consistency`

## 1. `fava` — `Fava::builder` (`crates/fava/src/lib.rs`, `src/uniffi.rs`)

```rust
#[derive(Clone)]
#[must_use]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct FavaBuilder { ... }

impl Fava {
    pub fn builder(
        publication_store: impl PublicationStore,
        event_cache: Arc<dyn EventCache>,
        pool: FavaRelayPoolsBuilder,
    ) -> FavaBuilder;
}

impl FavaBuilder {
    pub fn routers(mut self, routers: impl IntoIterator<Item = PreparedRouter>) -> Self;
    pub fn encryption_store(mut self, store: impl EncryptionStore) -> Self;
    pub fn recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self;
    pub fn build(self) -> Result<Fava, StoreFailure>;
}
```

### Removed (Clean Break, Constitution Principle V)
- `Fava::new(...)`
- `Fava::with_encryption_store(...)`
- `Fava::with_recent_check_capacity(...)`

### UniFFI (`crates/fava/src/uniffi.rs`)
```rust
#[uniffi::export]
impl FavaBuilder {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(
        publication_store: Arc<dyn AnyPublicationStore>,
        event_cache: Arc<dyn AnyEventCache>,
        pool: &Arc<FavaRelayPoolsBuilder>,
    ) -> Arc<Self>;

    #[uniffi::method(name = "routers")]
    fn uniffi_routers(&self, routers: Vec<Arc<PreparedRouter>>) -> Arc<Self>;

    #[uniffi::method(name = "recentCheckCapacity")]
    fn uniffi_recent_check_capacity(&self, capacity: u64) -> Arc<Self>;

    #[uniffi::method(name = "build")]
    fn uniffi_build(&self) -> Result<Arc<Fava>, Arc<StoreFailure>>;
}
```
- Each chained method returns a cloned modified copy (`Arc::new(self.clone().step(...))`), leaving the original builder untouched (matching `FavaRelayPoolsBuilder`, `SubscribeBuilder`, `PublishBuilder`).
- Swift usage:
  ```swift
  let fava = try FavaBuilder(store, cache, pool)
      .routers([outboxRouter(indexers: indexers), fallbackRouter(relays: relays)])
      .build()
  ```

### REPL (`examples/fava-repl/modules/fava/mod.rs`)
- Expose `Fava::builder(publication_store, event_cache, pool)` and `FavaBuilder` methods `.routers(...)`, `.recent_check_capacity(...)`, `.build()`.

---

## 2. `fava-subscriptions` — `FavaSubscriptions::builder` (`crates/fava-subscriptions/src/lib.rs`)

```rust
#[must_use]
pub struct FavaSubscriptionsBuilder { ... }

impl FavaSubscriptions {
    pub fn builder(
        routing: FavaRouting,
        relay_for: Arc<RelayFor>,
        settled: EventSettledCallback,
    ) -> FavaSubscriptionsBuilder;
}

impl FavaSubscriptionsBuilder {
    pub fn recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self;
    pub fn build(self) -> FavaSubscriptions;
}
```

### Removed
- `FavaSubscriptions::new(...)`
- `FavaSubscriptions::with_recent_check_capacity(...)`

---

## 3. `fava-relay` — `Relay::builder` (`crates/fava-relay/src/relay.rs`)

```rust
#[must_use]
pub struct RelayBuilder { ... }

impl Relay {
    pub fn builder(
        relay: RelayUrl,
        transport: Arc<dyn Transport>,
        input: EventInput,
    ) -> RelayBuilder;
}

impl RelayBuilder {
    pub fn req_debounce(mut self, req_debounce: Duration) -> Self;
    pub fn build(self) -> Relay;
}
```

### Removed
- `Relay::new(...)`
- `Relay::with_req_debounce(...)`

### `fava-relay-pools` (`crates/fava-relay-pools/src/lib.rs`)
- Existing `FavaRelayPools::builder(transport).req_debounce(...).build(input)` stays unchanged and internally calls `Relay::builder(url, transport, input).req_debounce(self.req_debounce).build()`.

---

## 4. `fava-router-outbox` — `OutboxRouter::builder` (`crates/routers/outbox/src/lib.rs`, `src/uniffi.rs`)

```rust
#[derive(Clone)]
#[must_use]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct OutboxRouterBuilder { ... }

impl OutboxRouter {
    pub fn builder(indexers: impl IntoIterator<Item = RelayUrl>) -> OutboxRouterBuilder;
}

impl OutboxRouterBuilder {
    pub fn author_max_write_relays(mut self, max: Option<usize>) -> Self;
    pub fn build(self) -> PreparedRouter;
}
```

### Removed
- `OutboxRouter::build(indexers)` (replaced by `OutboxRouter::builder(indexers).build()`).

### UniFFI (`crates/routers/outbox/src/uniffi.rs`)
- Project `OutboxRouterBuilder` (`new(indexers:)`, `authorMaxWriteRelays(max:)`, `build() -> Arc<PreparedRouter>`) alongside or replacing `outboxRouter(indexers:)` so Swift can set `authorMaxWriteRelays` pre-install without needing generic `Fava::router::<R>()`. (Clean break: replace `outboxRouter(indexers:)` with `OutboxRouterBuilder(indexers:)` to preserve one door.)

---

## 5. `fava-router-fallback` — `FallbackRouter::build(relays)` (`crates/routers/fallback/src/lib.rs`)

```rust
impl FallbackRouter {
    pub fn build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter;
}
```

- Matches `AppRouter::build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter` and existing UniFFI `fallbackRouter(relays: Vec<RelayUrl>) -> Arc<PreparedRouter>`.
- Runtime mutators (`add`, `remove`, `set`, `relays`) remain unchanged on the installed `FallbackRouter`.
