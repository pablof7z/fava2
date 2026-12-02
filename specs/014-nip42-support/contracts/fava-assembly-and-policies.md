# Contract: `fava-relay-pools`, `fava::builder`, & Shipped Policies

**Crates**: `fava-relay-pools` (`crates/fava-relay-pools`), `fava` (`crates/fava`), `fava-subscriptions`, `fava-publications`
**Feature**: `014-nip42-support`

## 1. `fava-relay-pools` Contract (`crates/fava-relay-pools/src/lib.rs`)

```rust
impl FavaRelayPools {
    pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder;

    /// Install the ordered NIP-42 policy chain before routers & delivery start.
    pub fn install_auth_policies(&self, policies: Arc<[Arc<dyn AuthenticationPolicy>]>);

    /// Select an existing Relay for `(url, account)`:
    /// 1. ExactAccount match if `account` is `Some(x)`,
    /// 2. Unattributed usable Relay for `url`,
    /// 3. Else create and pool a new unauthenticated Relay for `url`.
    /// Prunes redundant idle extra Relays for `url` while keeping at least 1 per known URL.
    pub fn relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay;

    /// All pooled Relays across all URLs (ordered by URL, then creation order).
    pub fn relays(&self) -> Live<Arc<[Relay]>>;

    /// Total active subscriptions summed across all pooled Relays.
    pub fn open_requests(&self) -> Live<usize>;
}
```

- `RelayMap = BTreeMap<RelayUrl, Relay>` is replaced by `Arc<[Relay]>` on `FavaRelayPools::relays()`.
- `FavaRelayPoolsBuilder` stays unchanged (`new` / `req_debounce` / `build`); auth policies enter through `Fava::builder(...).auth_policies(...)` (one door for `Fava` apps) and `FavaRelayPools::install_auth_policies(...)` for direct pool users.

## 2. `fava` Builder Contract (`crates/fava/src/lib.rs` & `src/uniffi.rs`)

### Rust API

```rust
#[derive(Clone)]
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
    pub fn auth_policies(mut self, policies: impl IntoIterator<Item = PreparedAuthPolicy>) -> Self;
    pub fn encryption_store(mut self, store: impl EncryptionStore) -> Self;
    pub fn recent_check_capacity(mut self, capacity: NonZeroUsize) -> Self;
    pub fn build(self) -> Result<Fava, StoreFailure>;
}
```

Already deleted on `master` when `FavaBuilder::build()` landed (Constitution Principle III & V — one door, zero shims):
- `Fava::new`
- `Fava::with_encryption_store`
- `Fava::with_recent_check_capacity`

Exact startup order inside `FavaBuilder::build(self)`:
1. `FavaPublications::open(self.publication_store)?`, build `FavaEvents` + `FavaObservations`, wire publication callbacks, `publications.restore_events()`, wait on `input.settled`.
2. `let relays = self.pool.build(input);`
3. Construct `FavaSubscriptions` (with `self.recent_check_capacity` applied if set) and `Fava` (with `self.encryption_store` attached if set).
4. Evaluate `self.auth_policies` with `&fava` → `fava.inner.relays.install_auth_policies(policies)` (**before routers and delivery**).
5. Evaluate `self.routers` with `&fava` → `fava.inner.routing.install(routers)`.
6. `fava.publications.start_delivery(...)` with account-aware `relay_for`.
7. Return `Ok(fava)`.

### UniFFI / Swift API (`crates/fava/src/uniffi.rs`)

```rust
#[fava_uniffi::export]
impl FavaBuilder {
    #[uniffi::constructor(name = "new")]
    fn uniffi_new(
        publication_store: Arc<dyn AnyPublicationStore>,
        event_cache: Arc<dyn AnyEventCache>,
        pool: &Arc<FavaRelayPoolsBuilder>,
    ) -> Arc<Self>;

    #[uniffi::method(name = "routers")]
    fn uniffi_routers(&self, routers: Vec<Arc<PreparedRouter>>) -> Arc<Self>;

    #[uniffi::method(name = "authPolicies")]
    fn uniffi_auth_policies(&self, policies: Vec<Arc<PreparedAuthPolicy>>) -> Arc<Self>;

    #[uniffi::method(name = "recentCheckCapacity")]
    fn uniffi_recent_check_capacity(&self, capacity: u64) -> Arc<Self>;

    #[uniffi::method(name = "build")]
    fn uniffi_build(&self) -> Result<Arc<Fava>, Arc<StoreFailure>>;
}
```

## 3. `PreparedAuthPolicy` & Shipped Policies (`crates/fava/src/auth.rs`)

```rust
#[derive(Clone)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct PreparedAuthPolicy(
    Arc<dyn Fn(&Fava) -> Arc<dyn AuthenticationPolicy> + Send + Sync>,
);

impl PreparedAuthPolicy {
    pub fn new<P: AuthenticationPolicy>(
        build: impl Fn(&Fava) -> P + Send + Sync + 'static,
    ) -> Self;
}

impl<P: AuthenticationPolicy> From<P> for PreparedAuthPolicy { ... }
impl From<Arc<dyn AuthenticationPolicy>> for PreparedAuthPolicy { ... }

pub struct AcceptUserRelays;

impl AcceptUserRelays {
    /// Auto-authenticate to relays listed in the acting account's NIP-65 kind 10002 list.
    pub fn prepare() -> PreparedAuthPolicy;
}
```

- `AcceptUserRelays` holds `Weak<fava::Inner>` (zero cycle), queries `observations.query` for `KIND_RELAY_LIST` (`10002`), checks all `r` tags (`read`, `write`, unmarked), uses `challenge.signer` (or logged-in session signer matching `account`), and returns `Some(AuthenticationDecision::Authenticate { signer })` on match or `None` otherwise.
- Re-exported from `fava`: `FavaBuilder`, `PreparedAuthPolicy`, `AcceptUserRelays`, `AuthenticationChallenge`, `AuthenticationDecision`, `AuthenticationDecisionFuture`, `AuthenticationPolicy`, `AuthIdentity`, `Decline`, `RelayAuthState`.

## 4. `fava-subscriptions` & `fava-publications` Wiring Contracts

- **`fava-subscriptions`**:
  - `type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;`
  - `refresh()` calls `relay_for(&relay, scope.session().map(Session::public_key))` and attaches `Option<AuthIdentity>` via `ReqOptions::with_auth`.
- **`fava-publications`**:
  - `start_delivery(..., relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static)`
  - Maintains `bound_signers: BTreeMap<PublicKey, Arc<dyn Signer>>` (updated on publish with signer and `bind_signer`).
  - `start_sends()` calls `(delivery.relay_for)(relay.clone(), record.session)` and `relay_handle.send(event.clone(), auth)`.
- **`fava` wiring inside `FavaBuilder::build()`**:
  - Subscriptions: `Arc::new(move |url: &RelayUrl, account: Option<PublicKey>| relays.relay(url.clone(), account))`
  - Publications: `move |url: RelayUrl, account: Option<PublicKey>| relays.relay(url, account)`
