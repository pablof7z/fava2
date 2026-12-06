# Data Model: Remove NIP-42 Signer Prop-Drilling and Bound Signer Retention

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

This document captures every removed, modified, and added type across `fava-relay`, `fava-publications`, `fava-subscriptions`, `fava`, and `examples/fava-repl`, together with the exact signer retention and state transitions.

---

## 1. Removed Entities

| Entity | Former Location | Reason Removed |
|---|---|---|
| `AuthIdentity` (`pub struct AuthIdentity { pub account: PublicKey, pub signer: Option<Arc<dyn Signer>> }`, `read_only`, `with_signer`, `Debug`) | `crates/fava-relay/src/auth.rs`, re-exported in `fava-relay` and `fava` | Replaced by plain `Option<PublicKey>` (`account`). Operations never carry signers for NIP-42 `AUTH`. |
| `AuthenticationChallenge.signer: Option<Arc<dyn Signer>>` | `crates/fava-relay/src/auth.rs` | `AuthenticationPolicy` owns obtaining the signer (`AuthContext::session()`, app key storage, or interactive approval). |
| `Inner.bound_signers: Mutex<BTreeMap<PublicKey, Arc<dyn Signer>>>` | `crates/fava-publications/src/lib.rs` | Existed solely to supply `AuthIdentity.signer` to `Relay::send`; caused permanent retention of ephemeral `.with_session(signer)` signers. |
| `Demand.auth: Option<AuthIdentity>` | `crates/fava-relay/src/requests.rs` | Redundant copy of `hooks.auth`; `Demand` reads `hooks.account` (`Option<PublicKey>`) directly from `Arc<ReqOptions>`. |
| `PendingEntry.signer: Option<Arc<dyn Signer>>` | `examples/fava-repl/modules/auth_prompt/prompt.rs` | Replaced by `session: Option<Live<Option<Session>>>` bound per `Fava` instance via `PreparedAuthPolicy::new`. |

---

## 2. Modified Entities

### 2.1 `fava-relay`

#### `AuthenticationChallenge` (public, `crates/fava-relay/src/auth.rs`)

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

- Derives `Debug, PartialEq, Eq` directly (manual `fmt::Debug` deleted).
- `evaluate_policies` passes `challenge.clone()` directly to each policy in the chain.

#### `ReqOptions` (public, `crates/fava-relay/src/relay.rs`)

```rust
#[derive(Clone)]
pub struct ReqOptions {
    pub groupable: bool,
    pub on_event_seen: Option<EventSeenHook>,
    pub on_eose: Option<Arc<dyn Fn() + Send + Sync>>,
    pub on_closed: Option<ClosedHook>,
    /// Acting account for NIP-42 authentication if the relay challenges or refuses this request.
    pub account: Option<PublicKey>,
}

impl ReqOptions {
    /// Attaches an acting account for NIP-42 authentication.
    pub fn with_account(mut self, account: PublicKey) -> Self {
        self.account = Some(account);
        self
    }
}
```

#### `Pending` (internal, `crates/fava-relay/src/relay.rs`)

```rust
struct Pending {
    event: Event,
    answers: Vec<PendingAnswer>,
    sent_on: u64,
    cancelled: bool,
    account: Option<PublicKey>,
    waiting_auth: Option<String>,
}
```

- Merge rule on duplicate `Relay::send(event, account)` for an already-pending `EventId`:
  `if entry.account.is_none() { entry.account = account; }`
- Holds zero `Arc<dyn Signer>`, so a cancelled `Pending` waiting for `OK` on a shared live socket retains no signer.

#### `Demand` & `Requests` account helpers (internal, `crates/fava-relay/src/requests.rs`)

```rust
pub(crate) struct Demand {
    pub(crate) filters: Vec<FilterSnapshot>,
    pub(crate) progress: Value<ReqProgress>,
    pub(crate) hooks: Arc<ReqOptions>,
    pub(crate) late: Option<u64>,
}
```

- `subscription_account(&self, id: u64) -> Option<PublicKey>`: returns `Some(pk)` when all holders (or `fold_for` when `holders` is empty) naming an account agree on `pk`, else `None` (no signer-upgrading branch).
- `waiting_auth_accounts(&self) -> Vec<Option<PublicKey>>`
- `active_accounts(&self) -> Vec<PublicKey>`

#### `InFlightAuth` (internal, `crates/fava-relay/src/relay.rs`) — unchanged shape, verified zero signer retention

- `InFlightAuth::Deciding`: holds `for_account: Option<PublicKey>`, `challenge: String`, `future: AuthenticationDecisionFuture`.
- `InFlightAuth::Signing`: created when policy returns `Some(AuthenticationDecision::Authenticate { signer })`; calls `signer.signature(&event)` and drops the local `Arc<dyn Signer>` immediately, retaining only `future: SignerFuture<Signature>` until the signature resolves or the connection drops.

---

### 2.2 `fava-publications`

#### `Inner` (internal, `crates/fava-publications/src/lib.rs`)

```rust
struct Inner {
    store: Arc<dyn PublicationStore>,
    records: Mutex<BTreeMap<PublicationId, Value<PublicationState>>>,
    emitted: Mutex<Option<EventCallback>>,
    stopped: Mutex<Option<EventStopCallback>>,
    intended: Mutex<Option<EventIntentionCallback>>,
    delivery: Mutex<Option<Delivery>>,
    running: Mutex<BTreeMap<PublicationId, CancellationToken>>,
    /// The signer each unsigned publication uses while signing is pending or in flight,
    /// in memory only. Removed immediately once signing resolves, on `stop()`, or on
    /// delivery exit/panic. Never populated for pre-signed events.
    signers: Mutex<BTreeMap<PublicationId, Arc<dyn Signer>>>,
    shutdown: CancellationToken,
}
```

#### Signer Lifecycle State Machine for One Publication `id`

```text
[Pre-signed Event]
  publish() ──► never inserted into Inner.signers (strong_count = 0 immediately)
                start_sends() passes record.session (Option<PublicKey>) to Relay::send

[Unsigned Event / EventBuilder]
  publish() ──► Inner.signers[id] = signer
                │
                ├──► stop(id) before or without start_delivery()
                │       └─► records.stopped = true ─► Inner.signers.remove(id) ─► dropped
                │
                └──► deliver() ─► signed_event()
                        │  clones signer from Inner.signers[id]
                        │  (keeps Entry::Occupied during .await so bind_signer cannot overwrite)
                        │  awaits signer.signature(&event).await
                        │  drops local signer handle immediately
                        │
                        ├──► Ok(sig):
                        │      1. publications.change(id): record.event.sig = Some(sig)  [under records lock]
                        │      2. Inner.signers.remove(id)                              [signer dropped BEFORE relay delivery finishes]
                        │      3. start_sends() passes record.session to Relay::send
                        │
                        ├──► Err(err):
                        │      1. publications.update(id): signing_error = Some(SignError::Signer(err))  [under records lock]
                        │      2. Inner.signers.remove(id)                                               [signer dropped]
                        │
                        └──► Cancelled (stop/shutdown) or Panic:
                               pinned signed_event future dropped ─► local signer dropped
                               DeliveryGuard::drop ─► finish_delivery() / panic path ─► Inner.signers.remove(id)

[Restored Unsigned Event after Restart]
  open()    ──► Inner.signers has no entry for id
  deliver() ──► signed_event() sees None ─► signing_error = Some(SignError::SignerUnavailable(author))
  bind_signer(signer):
            ──► under records.lock() then signers.lock() (strict lock order: records -> signers):
                filters records where event.sig.is_none()
                                   && event.pubkey == author
                                   && !stopped
                                   && !matches!(signing_error, Some(SignError::Signer(_)))
                inserts into signers only on Entry::Vacant(id)
                releases both locks, then calls self.resume(id) for newly bound ids
```

Lock-order rule: whenever both `records` and `signers` are locked together (`bind_signer`), `records` is acquired **before** `signers`, and no I/O happens under `signers`. Every other path (`publish`, `signed_event`, `stop`, `finish_delivery`) acquires them sequentially, never in `signers` -> `records` order.

---

### 2.3 `fava-subscriptions`

#### `SubscriptionScope` (new private struct, `crates/fava-subscriptions/src/lib.rs`)

```rust
struct SubscriptionScope {
    uses_relays: bool,
    uses_routers: bool,
    work_relays: BTreeSet<RelayUrl>,
    account: Option<PublicKey>,
}

impl SubscriptionScope {
    fn from_scope(scope: &Scope) -> Self {
        Self {
            uses_relays: scope.uses_relays(),
            uses_routers: scope.uses_routers(),
            work_relays: scope.work_relays().clone(),
            account: scope.session().map(Session::public_key),
        }
    }
}
```

- Projected at the start of `FavaSubscriptions::subscribe_with`; the incoming `Scope` (and any `Arc<dyn Signer>` inside `Session::Signer`) is dropped before the initial `refresh` returns and is never moved into the spawned refilter task.
- `refresh` passes `scope.account` to `relay_for(&relay, scope.account)` and attaches `options.with_account(account)` when `scope.account` is `Some(account)`.

---

### 2.4 `fava`

- `AcceptUserRelays` (`crates/fava/src/auth.rs`): retains `{ observations: FavaObservations, session: Live<Option<Session>> }` (unchanged struct). `decide` resolves the signer solely from `self.session.snapshot()` when `Some(Session::Signer(signer))` matches `challenge.account`.
- `LiveQuery::with_session` (`crates/fava/src/live_query.rs`): normalizes `session` to `Session::ReadOnly(session.into().public_key())` before storing in `settings.session`, so long-lived read queries never retain a signer.
- `PublicationRecord` (`fava-publications`) and `Scope` / `Session` (`fava-scope`): **unchanged** — zero persistence format or storage changes.

---

### 2.5 `examples/fava-repl`

#### `BoundAuthPrompt` & `PendingEntry` (internal, `examples/fava-repl/modules/auth_prompt/prompt.rs`)

```rust
struct BoundAuthPrompt {
    prompt: AuthPrompt,
    session: Live<Option<Session>>,
}

struct PendingEntry {
    id: u64,
    relay: RelayUrl,
    challenge: String,
    account: Option<PublicKey>,
    session: Option<Live<Option<Session>>>,
    reply: oneshot::Sender<Option<AuthenticationDecision>>,
}
```

- `resolve_signer(account: Option<PublicKey>, session: Option<&Live<Option<Session>>>) -> Option<Arc<dyn Signer>>`:
  returns `Some(Arc::clone(signer))` iff `account == Some(pk)` and `session.snapshot().as_ref()` is `Some(Session::Signer(signer))` with `signer.public_key() == pk`.
- `PendingEntry::snapshot()` computes `has_signer: resolve_signer(self.account, self.session.as_ref()).is_some()`.
- `AuthPrompt::approve(id)` resolves the signer live via `resolve_signer` under lock; if `None`, returns `Err("auth challenge #{id} has no signer; use approve_as({id}, signer)")` without removing the pending entry.
- `AuthPrompt::policy(&self)` returns `PreparedAuthPolicy::new(move |ctx| BoundAuthPrompt { prompt: prompt.clone(), session: ctx.session() })`, so a single `AuthPrompt` can safely back multiple `Fava` instances with independent sessions.
