# Data Model: NIP-42 Relay Authentication

**Feature**: `014-nip42-support`
**Date**: 2026-12-02

## 1. Primitives (`fava-primitives`)

| Symbol | Definition | Notes |
|---|---|---|
| `KIND_AUTH` | `pub const KIND_AUTH: Kind = Kind::new(22242);` | NIP-42 client authentication event kind (`crates/fava-primitives/src/kind.rs`). |

## 2. Wire Frames (`fava-relay`)

### `ClientMessage` (addition)

| Variant | Wire JSON | Notes |
|---|---|---|
| `Auth(Event)` | `["AUTH", <event-json>]` | Kind `22242` signed event written verbatim (no re-verification). |

### `RelayMessage` (addition)

| Variant | Wire JSON | Notes |
|---|---|---|
| `Auth { challenge: String }` | `["AUTH", "<challenge>"]` | Decodes 2-element array `["AUTH", "<string>"]`. |

### `auth_required` Classifier (internal to `fava-relay`)

```rust
fn is_auth_required(message: &str) -> bool {
    message
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix == "auth-required")
}
```

## 3. Public Authentication Types (`fava-relay`)

### `RelayAuthState`

Exposed via `Relay::authentication(&self) -> Live<RelayAuthState>` (one socket, one state):

| Variant | Meaning |
|---|---|
| `Unauthenticated` | Socket has not been asked to authenticate (or reset on reconnect). |
| `Requested` | Relay sent `AUTH`; policy chain is evaluating (including waiting on an interactive UI prompt). |
| `Authenticating(PublicKey)` | Policy returned a signer; signing via `Signer::signature` or awaiting relay `OK` for `AUTH`. |
| `Authenticated(PublicKey)` | Relay answered `OK true` for `AUTH`; socket is attributed to `PublicKey`. |
| `Rejected(String)` | Policy declined, signing failed, or relay answered `AUTH` with `OK false <reason>`. |

### `AuthIdentity`

| Field | Type | Meaning |
|---|---|---|
| `account` | `PublicKey` | Acting account resolved at operation start (`Scope::session().public_key()` or `PublicationRecord.session`). |
| `signer` | `Option<Arc<dyn Signer>>` | Operation's signer (`Session::Signer` or bound publication signer), if available. |

### `AuthenticationChallenge`

| Field | Type | Meaning |
|---|---|---|
| `relay` | `RelayUrl` | Challenging relay URL. |
| `challenge` | `String` | Latest challenge string from `["AUTH", "<challenge>"]`. |
| `account` | `Option<PublicKey>` | Acting account of the refused/active work, or `None` if anonymous/mixed. |
| `signer` | `Option<Arc<dyn Signer>>` | Available signer for `account`, if any. |

No `attempt` or `generation` field.

### `AuthenticationDecision` & `Decline`

- `AuthenticationDecision::{ Authenticate { signer: Arc<dyn Signer> }, Decline }`
- `AuthenticationPolicy::decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture` returns `Option<AuthenticationDecision>`:
  - `Some(decision)` stops chain evaluation.
  - `None` continues to the next policy (reaching the end declines).
- `Decline`: unit struct returning `Some(AuthenticationDecision::Decline)`.

## 4. Single-Socket `Relay` State (`fava-relay`)

`Relay` owns **strictly one** WebSocket connection. Additions to existing `Inner`:

| Field | Type | Role |
|---|---|---|
| `auth_policies` | `Arc<[Arc<dyn AuthenticationPolicy>]>` | Ordered policy chain. |
| `authentication` | `Value<RelayAuthState>` | Public live signal exposed via `Relay::authentication()`. |
| `auth` | `Mutex<AuthTracker>` | Internal auth bookkeeping for the current session (reset on every reconnect). |

### `AuthTracker` (Internal, Reset on Reconnect)

```rust
struct AuthTracker {
    challenge: Option<String>,
    phase: InternalAuthPhase,
    declined_anonymous: bool,
    declined_accounts: BTreeSet<PublicKey>,
}

enum InternalAuthPhase {
    Idle,
    Deciding { for_account: Option<PublicKey> },
    Signing { account: PublicKey },
    AwaitingOk { event_id: EventId, account: PublicKey },
    Authenticated(PublicKey),
    RelayRejected { message: String },
}
```

### Additions to `Pending` and `Request` / `Demand`

- **`Pending` (send)**:
  - `auth: Option<AuthIdentity>` — acting account + optional signer.
  - `waiting_auth: Option<String>` — `Some(auth_required_message)` when parked on `OK false auth-required:`. Excluded from reply timeouts.
- **`Demand` / `Request` (`requests.rs`)**:
  - `Demand.auth: Option<AuthIdentity>` (from `ReqOptions::auth`).
  - `Request.waiting_auth: Option<String>` when parked on `CLOSED auth-required:`. `ReqState` stays `Pending` / `Active` (never `Closed`) while parked.

### Pool Query Method on `Relay`

`Relay` owns its attribution and decline rules; `FavaRelayPools` queries it without duplicating state:

- `Relay::account_match(&self, account: Option<PublicKey>) -> RelayAccountMatch`:
  - `ExactAccount`: `account == Some(x)` and the socket is `Signing { account: x }`, `AwaitingOk { account: x, .. }`, or `Authenticated(x)`.
  - `Unattributed`: not attributed to an account, not `RelayRejected`, and `account` is not in `declined_accounts` (or `None` and `!declined_anonymous`).
  - `Incompatible`: attributed to a different account `y != x`, or `RelayRejected`, or already declined for `x`.

## 5. Multi-`Relay` Pool Model (`fava-relay-pools`)

`FavaRelayPools` owns pooling of single-socket `Relay` instances per `RelayUrl`:

| Field | Type | Role |
|---|---|---|
| `transport` | `Arc<dyn Transport>` | Transport passed to new `Relay` instances. |
| `input` | `EventInput` | Event ingestion sink passed to new `Relay` instances. |
| `req_debounce` | `Duration` | Debounce passed to `RelayBuilder::req_debounce`. |
| `auth_policies` | `Mutex<Arc<[Arc<dyn AuthenticationPolicy>]>>` | Installed once by `FavaBuilder::build()` before routers and delivery start. |
| `by_url` | `Mutex<BTreeMap<RelayUrl, Vec<Relay>>>` | Ordered list of `Relay` instances per URL (starts with 1 per URL). |
| `relays` | `Value<Arc<[Relay]>>` | Public live flat snapshot of all pooled `Relay`s (sorted by URL, then creation order). |

### Pool Selection Algorithm (`FavaRelayPools::relay(url, account)`)

```mermaid
flowchart LR
    W["pool.relay(url, account)"] --> P["Prune redundant idle extra Relays for url (keep >= 1)"]
    P --> Q1{"Existing Relay with ExactAccount?"}
    Q1 -->|Yes| S1["Return matching authenticated Relay"]
    Q1 -->|No| Q2{"Existing Relay with Unattributed?"}
    Q2 -->|Yes| S2["Return shared unauthenticated Relay"]
    Q2 -->|No| S3["Create new unauthenticated Relay, append, publish relays()"]
```

- **Unauthenticated sharing**: 5 accounts requesting `wss://r1` hit `Q2 = Yes` and share **1 `Relay` (1 socket)**.
- **In-place auth split**: When `Relay` #1 authenticates in place as Bob:
  - Bob's future calls hit `Q1 = Yes` → reuse `Relay` #1.
  - Alice's existing `REQ` keeps running on `Relay` #1.
  - Alice's *new* call sees `Relay` #1 as `Incompatible` → `Q1 = No`, `Q2 = No` → creates `Relay` #2 (`Unauthenticated`).
- **Idle cleanup**: Redundant extra `Relay`s for a URL that are `Connection::Disconnected` with no open subscriptions or pending sends are pruned on lookup while always retaining at least 1 `Relay` per known URL.

## 6. `Relay` Authentication State Transitions (Per Socket Session)

```mermaid
stateDiagram-v2
    [*] --> Unauthenticated: connect opens
    Unauthenticated --> Requested: AUTH frame received (or waiting auth-required + stored challenge)
    Requested --> Authenticating: Policy returns Authenticate(signer)
    Requested --> Rejected: Policy returns Decline / None
    Authenticating --> Authenticated: signer.signature() + write AUTH + OK true
    Authenticating --> Rejected: SignerError or OK false
    Rejected --> Requested: New account work gets auth-required (policy decline only, not OK false)
    Authenticated --> Unauthenticated: transport disconnect
    Rejected --> Unauthenticated: transport disconnect
    Requested --> Unauthenticated: transport disconnect (cancels in-flight policy)
    Authenticating --> Unauthenticated: transport disconnect (cancels in-flight signing)
```

### Frame Handling Rules

| Frame | Condition | Result |
|---|---|---|
| `AUTH <c2>` | `phase == Idle` | Store `challenge = Some(c2)`; if candidate `(account, signer)` is not declined, set `RelayAuthState::Requested` and start policy chain. |
| `AUTH <c2>` | `Deciding / Signing / AwaitingOk / Authenticated / RelayRejected` | Update stored `challenge = Some(c2)` only; no cancellation, no generation counter. |
| `CLOSED <sub_id> <msg>` | `is_auth_required(msg)` and socket can still authenticate for request's account | Keep request open (`waiting_auth = Some(msg)`); if `challenge.is_some()` and `phase == Idle`, start policy chain. |
| `CLOSED <sub_id> <msg>` | Otherwise | Transition to `ReqState::Closed(msg)` and fire `on_closed`. |
| `OK <id> true <msg>` | `id` matches `AwaitingOk.event_id` | Set `Authenticated(account)`; clear `waiting_auth` and rewrite all open `REQ`s under their ids; rewrite all waiting sends. |
| `OK <id> false <msg>` | `id` matches `AwaitingOk.event_id` | Set `RelayRejected { message }` + `RelayAuthState::Rejected(message)`; close all waiting `REQ`s and refuse all waiting sends with `message`. |
| `OK <id> false <msg>` | Matches `Pending` send, `is_auth_required(msg)`, and socket can still authenticate for send's account | Keep `SendHandle` pending (`waiting_auth = Some(msg)`, no reply timeout); if `challenge.is_some()` and `phase == Idle`, start policy chain. |
| `OK <id> false <msg>` | Matches `Pending` send, otherwise | Resolve `SendHandle` with `SendOutcome::Refused { message }`. |

## 7. Assembly Entities (`fava`)

### `FavaBuilder`

Non-generic, `#[derive(Clone)]`, UniFFI `Object`:

| Field | Type | Default |
|---|---|---|
| `publication_store` | `Arc<dyn PublicationStore>` | Required in `Fava::builder(...)` |
| `event_cache` | `Arc<dyn EventCache>` | Required in `Fava::builder(...)` |
| `pool` | `FavaRelayPoolsBuilder` | Required in `Fava::builder(...)` |
| `routers` | `Vec<PreparedRouter>` | `vec![]` |
| `auth_policies` | `Vec<PreparedAuthPolicy>` | `vec![]` |
| `encryption_store` | `Option<Arc<dyn EncryptionStore>>` | `None` |
| `recent_check_capacity` | `Option<NonZeroUsize>` | `None` (uses `fava-subscriptions` default) |

### `PreparedAuthPolicy` & `AcceptUserRelays`

- `PreparedAuthPolicy`: `Clone` + UniFFI `Object`, wraps `Arc<dyn Fn(&Fava) -> Arc<dyn AuthenticationPolicy> + Send + Sync>`.
- `AcceptUserRelays::prepare() -> PreparedAuthPolicy`: holds `Weak<fava::Inner>` (zero reference cycle), queries `observations.query` for `KIND_RELAY_LIST` (`10002`), checks `r` tags (`read`, `write`, or unmarked), and returns `Some(AuthenticationDecision::Authenticate { signer })` when matched with an available signer, else `None`.

## 8. Persistence Impact

- **`fava-publications-store-json`**: Zero schema changes (`PublicationRecord.session` is already persisted).
- **`fava-event-store`**: Zero schema changes (`AUTH` events are never stored; events read over auth carry no account visibility tag).
