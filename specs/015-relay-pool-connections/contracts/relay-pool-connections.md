# Contract: Single-Socket `Relay` & Multi-`Relay` `FavaRelayPools`

**Crates**: `fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-publications`, `fava`, `fava-transport-mock`
**Feature**: `015-relay-pool-connections`

## 1. `fava-relay` (`crates/fava-relay/src/relay.rs` & `lib.rs`)

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayAuthState {
    Unauthenticated,
    Requested,
    Authenticating(PublicKey),
    Authenticated(PublicKey),
    Rejected(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayAccountMatch {
    ExactAccount,
    Unattributed,
    Incompatible,
}

impl Relay {
    /// Live NIP-42 authentication state of this single socket.
    /// Starts `Unauthenticated` and resets to `Unauthenticated` on disconnect.
    pub fn authentication(&self) -> Live<RelayAuthState>;

    /// Reports whether this single socket can serve work for `account`.
    pub fn account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch;

    /// Returns true when this relay has no active requests and no pending sends.
    pub fn is_idle(&self) -> bool;
}
```

- `Relay` owns strictly one WebSocket connection.
- Test-only helper (or internal state setter under `#[cfg(test)]` / crate test hooks) lets `fava-relay-pools` unit/BDD tests exercise `ExactAccount` / `Incompatible` pool splits before `014-nip42-support` lands the wire `AUTH` state machine.

## 2. `fava-relay-pools` (`crates/fava-relay-pools/src/lib.rs`)

```rust
impl FavaRelayPools {
    pub fn builder(transport: Arc<dyn Transport>) -> FavaRelayPoolsBuilder;

    /// Select or create a single-socket `Relay` for `(url, account)`:
    /// 1. Prune redundant extra `Disconnected + is_idle()` Relays for `url` (keep >= 1).
    /// 2. Return first `ExactAccount` match if `account.is_some()`.
    /// 3. Return first `Unattributed` match.
    /// 4. Create, store, publish, and return a new unauthenticated `Relay`.
    pub fn relay(&self, url: RelayUrl, account: Option<PublicKey>) -> Relay;

    /// Flat live list of all pooled `Relay` handles ordered by `(url, creation_order)`.
    pub fn relays(&self) -> Live<Arc<[Relay]>>;

    /// Sum of active subscriptions across all pooled `Relay` handles.
    pub fn open_requests(&self) -> Live<usize>;
}
```

- Deletes `pub type RelayMap = BTreeMap<RelayUrl, Relay>;` (clean break; all 5 Rust files updated in same change).
- `FavaRelayPoolsBuilder` (`crates/fava-relay-pools/src/uniffi.rs`) is unchanged.

## 3. `fava-subscriptions` & `fava-publications`

### `crates/fava-subscriptions/src/lib.rs`
```rust
type RelayFor = dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync;
```
- `refresh()` computes `let account = scope.session().map(Session::public_key);` and calls `relay_for(&relay, account)`.

### `crates/fava-publications/src/lib.rs`
```rust
pub fn start_delivery(
    &self,
    routing: FavaRouting,
    relay_for: impl Fn(RelayUrl, Option<PublicKey>) -> Relay + Send + Sync + 'static,
)
```
- `start_sends()` calls `(delivery.relay_for)(relay.clone(), record.session)`.

### `crates/fava/src/lib.rs`
- Subscriptions closure: `Arc::new(move |url: &RelayUrl, account: Option<PublicKey>| relays.relay(url.clone(), account))`
- Publications closure: `move |url: RelayUrl, account: Option<PublicKey>| relays.relay(url, account)`

## 4. `fava-transport-mock` (`crates/fava-transport-mock/src/lib.rs`)

- Replace single overwriting `RelayState.session` with concurrent per-connection sessions so multiple pooled `Relay` instances targeting the same `RelayUrl` operate simultaneously in stepped and automatic modes without overwriting each other.

## 5. `examples/fava-repl`

- `modules/fava_relay_pools.rs`:
  - `pool.relays()` binds `Live<Arc<[Relay]>>` and watches `connection()`, `connect_error()`, `authentication()`, `subscriptions()`.
  - `pool.relay(url)` continues accepting 1 arg (default `account: None`) plus optional 2nd pubkey arg so existing `.fava` scripts remain compatible.
- `modules/fava_relay/mod.rs`: binds `Relay::authentication()`.
- `modules/fava_relay/relay_cards.rs` & `src/value.rs`: `PoolCard` renders one row per pooled `Relay` (showing URL, connection state, auth badge when non-`Unauthenticated`, and REQ count); `RelayCard` displays `RelayAuthState` in its header; `relay_list_json` includes `"authentication"`.
