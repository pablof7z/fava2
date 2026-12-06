# Contract: `fava-relay` Public NIP-42 & Operation API

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [../spec.md](../spec.md)

## Breaking Changes (Clean Break, No Shims)

### Removed Exports (`fava_relay` and `fava` re-export)

- `AuthIdentity` is deleted completely (`crates/fava-relay/src/auth.rs`, `crates/fava-relay/src/lib.rs`, `crates/fava/src/lib.rs`).

### Changed Types and Signatures

#### `AuthenticationChallenge`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuthenticationChallenge {
    /// URL of the challenging relay.
    pub relay: RelayUrl,
    /// Challenge string sent by the relay in `["AUTH", "<challenge>"]`.
    pub challenge: String,
    /// Acting account of the refused or unanimous active work, or `None` if anonymous or mixed.
    pub account: Option<PublicKey>,
}
```

- `signer` field is removed.
- `AuthenticationPolicy::decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture` and `AuthenticationDecision::{Authenticate { signer }, Decline}` keep their exact signatures; the policy is solely responsible for obtaining `signer`.

#### `ReqOptions`

```rust
#[derive(Clone)]
pub struct ReqOptions {
    pub groupable: bool,
    pub on_event_seen: Option<EventSeenHook>,
    pub on_eose: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_closed: Option<ClosedHook>,
    pub account: Option<PublicKey>,
}

impl ReqOptions {
    pub fn with_account(mut self, account: PublicKey) -> Self {
        self.account = Some(account);
        self
    }
}
```

- `pub auth: Option<AuthIdentity>` -> `pub account: Option<PublicKey>`.
- `pub fn with_auth(self, auth: AuthIdentity) -> Self` -> `pub fn with_account(self, account: PublicKey) -> Self`.

#### `Relay::send`

```rust
impl Relay {
    pub fn send(&self, event: Event, account: Option<PublicKey>) -> SendHandle;
}
```

- Second parameter changes from `auth: Option<AuthIdentity>` to `account: Option<PublicKey>`.

## Preserved Behavioral Guarantees

1. **Wire `AUTH` and `auth-required:` ownership stays in `fava-relay`**:
   - Proactive `AUTH` evaluates the policy chain with the unanimous active `account` across open `Req`s and pending sends, or `None` when anonymous/mixed.
   - `CLOSED auth-required:` and `OK false auth-required:` park the affected `Req` or `Pending` send without firing `on_closed` or resolving `SendHandle` while the socket can still authenticate for that operation's `account`.
   - On `AUTH` `OK true`, `RelayAuthState` becomes `Authenticated(account)`, every open `REQ` on the socket is rewritten under its subscription ID, and waiting sends are rewritten.
   - On policy decline / chain fall-through / signing error / relay `AUTH` `OK false`, waiting `Req`s close with `ReqState::Closed(message)` (firing `on_closed`) and waiting sends resolve to `SendOutcome::Refused { message }`.
2. **Duplicate `Relay::send` account resolution**:
   - If an already-pending `EventId` has `account: None` and a second caller passes `Some(pk)`, `entry.account` upgrades to `Some(pk)`. If `entry.account` is already `Some`, it is kept unchanged.
3. **Zero signer retention in `fava-relay`**:
   - `fava-relay` stores zero `Arc<dyn Signer>` values in `Pending`, `Demand`, `ReqOptions`, `AuthTracker`, or `AuthenticationChallenge`.
   - When a policy returns `AuthenticationDecision::Authenticate { signer }`, `handle_auth_step` calls `signer.signature(&event)` and immediately drops `signer`, holding only the signing future until it resolves or the transport disconnects.
