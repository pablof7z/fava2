# Contract: `fava-relay` Single-Socket NIP-42 Wire, Auth State, & Policy Surface

**Crate**: `fava-relay` (`crates/fava-relay`)
**Feature**: `014-nip42-support`

## 1. Wire Messages (`crates/fava-relay/src/wire.rs`)

```rust
pub enum ClientMessage {
    Event(Event),
    Req {
        subscription_id: String,
        filters: Vec<FilterSnapshot>,
    },
    Close {
        subscription_id: String,
    },
    Auth(Event),
}

pub enum RelayMessage {
    Event {
        subscription_id: String,
        event: Event,
    },
    Eose {
        subscription_id: String,
    },
    Closed {
        subscription_id: String,
        message: String,
    },
    Ok {
        event_id: EventId,
        accepted: bool,
        message: Option<String>,
    },
    Notice {
        message: String,
    },
    Auth {
        challenge: String,
    },
}
```

- `encode(&ClientMessage::Auth(event))` produces `["AUTH", <event-json>]`.
- `decode(r#"["AUTH","challenge-string"]"#)` returns `Ok(Some(RelayMessage::Auth { challenge: "challenge-string".into() }))`.
- Missing or non-string challenge returns `Err(WireError)`; unknown message verbs return `Ok(None)`.

## 2. Public Auth Types (`crates/fava-relay/src/auth.rs`, re-exported at crate root)

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelayAuthState {
    Unauthenticated,
    Requested,
    Authenticating(PublicKey),
    Authenticated(PublicKey),
    Rejected(String),
}

#[derive(Clone)]
pub struct AuthIdentity {
    pub account: PublicKey,
    pub signer: Option<Arc<dyn Signer>>,
}

impl AuthIdentity {
    pub fn read_only(account: PublicKey) -> Self;
    pub fn with_signer(signer: Arc<dyn Signer>) -> Self;
}

pub struct AuthenticationChallenge {
    pub relay: RelayUrl,
    pub challenge: String,
    pub account: Option<PublicKey>,
    pub signer: Option<Arc<dyn Signer>>,
}

pub enum AuthenticationDecision {
    Authenticate { signer: Arc<dyn Signer> },
    Decline,
}

pub type AuthenticationDecisionFuture =
    Pin<Box<dyn Future<Output = Option<AuthenticationDecision>> + Send + 'static>>;

pub trait AuthenticationPolicy: Send + Sync + 'static {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Decline;

impl AuthenticationPolicy for Decline { ... }
```

## 3. `Relay`, `RelayBuilder`, & `ReqOptions` (`crates/fava-relay/src/relay.rs`)

Each `Relay` owns **strictly one** WebSocket connection.

```rust
#[must_use = "a relay is not started until `.build()`"]
pub struct RelayBuilder { ... }

impl RelayBuilder {
    pub fn req_debounce(self, req_debounce: Duration) -> Self;
    pub fn auth_policies(
        self,
        policies: impl Into<Arc<[Arc<dyn AuthenticationPolicy>]>>,
    ) -> Self;
    pub fn build(self) -> Relay;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelayAccountMatch {
    ExactAccount,
    Unattributed,
    Incompatible,
}

impl Relay {
    pub fn builder(
        relay: RelayUrl,
        transport: Arc<dyn Transport>,
        input: EventInput,
    ) -> RelayBuilder;

    /// Live single-socket NIP-42 authentication state.
    pub fn authentication(&self) -> Live<RelayAuthState>;

    /// Used by `FavaRelayPools` to decide whether this socket matches `account`.
    pub fn account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch;

    /// Returns true when this relay currently has no active requests or pending sends.
    pub fn is_idle(&self) -> bool;

    /// One door for sending an event with optional acting identity.
    pub fn send(&self, event: Event, auth: Option<AuthIdentity>) -> SendHandle;

    /// Existing request door; acting identity travels on `ReqOptions`.
    pub fn request(&self, filters: Vec<FilterSnapshot>, hooks: ReqOptions) -> Req;
}

impl ReqOptions {
    pub fn with_auth(self, auth: AuthIdentity) -> Self;
}
```

- `Relay::new` and `Relay::with_req_debounce` were already replaced on `master` by `Relay::builder(relay, transport, input)...build()`; `014-nip42-support` adds `RelayBuilder::auth_policies(...)`.

## 4. AUTH Signing & Non-Leakage Contracts

- Kind `22242` event constructed with `pubkey: signer.public_key()`, `created_at: Timestamp::now()`, `kind: KIND_AUTH`, `tags: [["relay", url], ["challenge", challenge]]`, `content: ""`, `id: compute_id(...)`.
- Signed via `signer.signature(&event).await` with no timeout; written verbatim via `ClientMessage::Auth(event)` with zero re-verification.
- `AUTH` events are never forwarded to `EventInput`.
- `ReqState` (`Pending | Active | Closed(String)`), `SendOutcome` (`Accepted | Refused`), and `fava-publications::RelayAnswer` gain zero authentication variants.
