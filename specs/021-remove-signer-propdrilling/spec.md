# Feature Specification: Remove NIP-42 Signer Prop-Drilling and Bound Signer Retention

**Feature Branch**: `021-remove-signer-propdrilling`

**Created**: 2026-12-06

**Status**: Planned

**Input**: Consumer report in `feedback/fava-publications-ephemeral-signer-retention.md` and user decisions (2026-12-06):

> like I think how ndk and rust-nostr do it would make more sense; a signature is gotten, then, once we have the signature we shouldn't need the signer at all anymore; if there's a need to nip42 auth to the relay that would be a concern of the codepath that deals with nip42

> option A sounds directionally correct. -- I'm assuming this should simplify things / reduce LOC?

> propdrilling the signer for the auth is fucking insane! the auth policy should take care of that!!!

> /speckit-plan ok, let's go this simplified route -- this does mean that an app cannot show why an event hasn't been published yet (i.e. waiting on relay to connect, waiting on authentication, etc) -- but that's an ok trade off until we need it if it simplifies things

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Immediate Ephemeral Signer Release After Signing (Priority: P1)

A long-lived daemon (such as `tts29d`) keeps its own daemon signer logged in on `Fava`, and handles individual publish requests using one-shot ephemeral signers passed via `.with_session(ephemeral_signer)`. Once `fava-publications` obtains the event's BIP-340 signature from `signer.signature(&event).await` and persists the signed event, it drops the signer immediately — before relay delivery completes, even if a target relay is offline or retrying. Pre-signed events published with `.with_session(ephemeral_signer)`, stopped publications (with or without `start_delivery()`), failed signing attempts, subscriptions, and live queries never retain the ephemeral signer either.

**Why this priority**: Directly fixes the production private-key memory leak reported in `feedback/fava-publications-ephemeral-signer-retention.md`, where `Inner.bound_signers` in `fava-publications` retained every per-publish `.with_session(signer)` forever and `fava-subscriptions` retained `Scope` (holding `Session::Signer`) for the lifetime of the subscription.

**Independent Test**: Construct an ephemeral `Arc<LocalSigner>` alongside a `Weak<LocalSigner>`, publish a draft (and a pre-signed event) with `.with_session(ephemeral)` to a stepped/offline relay, drop the caller's `Arc`, and verify `weak.strong_count() == 0` immediately after signing completes (while relay delivery is still pending), after `stop()`, after signing error, and immediately after `FavaSubscriptions::subscribe()` / `LiveQuery::with_session()`.

**Acceptance Scenarios**:

1. **Given** a `FavaPublications` (or `Fava`) instance with delivery started targeting a stepped relay that has not yet answered `OK`, **When** a caller publishes an unsigned draft with `.with_session(ephemeral)` and drops its `Arc<LocalSigner>`, **Then** once `record.event.sig.is_some()` is observed, `weak.strong_count()` is `0` even while relay delivery is still in flight, and the signed event still delivers and lands `Accepted` once the relay replies `OK true`.
2. **Given** a pre-signed `Event`, **When** a caller publishes it with `.with_session(ephemeral)` and drops its `Arc<LocalSigner>`, **Then** `fava-publications` never inserts the signer into any map and `weak.strong_count()` is `0` immediately after `publish()` returns.
3. **Given** an unsigned publication waiting to sign (either opened without `start_delivery()`, or awaiting a deferred async signer under `start_delivery()`), **When** `stop(id)` is called, **Then** the signer entry is removed, any in-flight signing future is dropped, and `weak.strong_count()` becomes `0`.
4. **Given** an unsigned publication whose signer returns `Err(SignerError)` (`SignError::Signer`), **When** signing fails, **Then** the signer entry is removed immediately and `weak.strong_count()` becomes `0`.
5. **Given** a restored unsigned publication after restart, **When** `bind_signer(signer)` (or `Fava::log_in(signer)`) is called, **Then** `fava-publications` binds `signer` only to unsigned, unfinished, non-refused publications for that author that have no signer yet (preserving concurrent in-flight signing without double-binding), signs them, and drops `signer` immediately after signing; calling `bind_signer` when only pre-signed publications exist retains zero signers.
6. **Given** an ephemeral signer passed via `Scope::default().with_session(ephemeral)` to `FavaSubscriptions::subscribe(...)` (or `Fava::subscribe(...).with_session(ephemeral)` / `LiveQuery::with_session(ephemeral)`), **When** the caller drops its `Arc<LocalSigner>` while the subscription or live query remains open, **Then** `weak.strong_count()` is `0` immediately while `challenge.account == Some(ephemeral.public_key())` continues to be forwarded to `fava-relay`.

---

### User Story 2 - Account-Only NIP-42 Context Without Signer Prop-Drilling (Priority: P1)

`fava-relay` owns wire NIP-42 `AUTH` execution and `auth-required:` parking/retry, while `AuthenticationPolicy` owns obtaining the signer to authenticate with. Operations (`Relay::send` and `ReqOptions`) pass only `Option<PublicKey>` (`account`), never a signer. `AuthIdentity` and `AuthenticationChallenge.signer` are removed workspace-wide. Neither `fava-relay`, `fava-publications`, nor `fava-subscriptions` carries, merges, or retains signers for NIP-42 `AUTH`; only `fava-relay`'s transient `InFlightAuth::Signing` step calls `signer.signature(&event)` after a policy returns `AuthenticationDecision::Authenticate { signer }`.

**Why this priority**: Enforces the user's architectural boundary (*"propdrilling the signer for the auth is fucking insane! the auth policy should take care of that!!!"*) and removes ~85–105 production LOC of `AuthIdentity` and signer-merging code across `fava-relay`, `fava-publications`, `fava-subscriptions`, and `fava`.

**Independent Test**: Run `fava-relay`, `fava-relay-pools`, `fava-publications`, `fava-subscriptions`, `fava-transport-websocket`, and `fava` unit and BDD suites verifying `Relay::send(event, Option<PublicKey>)`, `ReqOptions::with_account(PublicKey)`, `AuthenticationChallenge { relay, challenge, account }`, `AcceptUserRelays` auto-auth via `AuthContext::session()`, `auth-required:` parking/retry on reads and writes, multi-account pool splitting, and logged-out app-policy sign-in.

**Acceptance Scenarios**:

1. **Given** a `fava-relay` `Relay` with an `AuthenticationPolicy`, **When** a caller opens a `Req` with `ReqOptions::default().with_account(alice_pk)` or calls `relay.send(event, Some(alice_pk))` and the relay sends `AUTH` (proactively or alongside `auth-required:`), **Then** the policy receives `AuthenticationChallenge { relay, challenge, account: Some(alice_pk) }` (with no `signer` field), and returning `Some(AuthenticationDecision::Authenticate { signer })` signs kind `22242`, sends `ClientMessage::Auth`, and retries parked REQs and sends on `OK true`.
2. **Given** a `Fava` instance with `AcceptUserRelays::prepare()` and Alice logged in with a signer, **When** Alice subscribes or publishes (including republishing Bob's pre-signed event) to a challenging relay in Alice's cached kind `10002` list, **Then** `AcceptUserRelays` resolves Alice's signer from `AuthContext::session()`, authenticates silently, and delivers the read or write without any prop-drilled signer.
3. **Given** a `Fava` instance with `AcceptUserRelays::prepare()`, Alice logged in, and an operation overridden via `.with_session(bob_signer)` targeting a challenging relay in Bob's kind `10002` list, **When** the relay challenges with `account: Some(bob_pk)`, **Then** `AcceptUserRelays` does not substitute Alice's signer and falls through (`None`), letting an app-supplied `AuthenticationPolicy` supply Bob's signer if desired.
4. **Given** a restored pre-signed publication with `record.session == Some(alice_pk)`, **When** `FavaPublications` resumes delivery targeting a challenging relay without `bind_signer` ever being called, **Then** `Relay::send(event, Some(alice_pk))` passes `Some(alice_pk)` to the auth policy so an app policy (or `AcceptUserRelays` once Alice is logged in) authenticates and lands the publication `Accepted`.

---

### User Story 3 - Interactive REPL `AuthPrompt` Resolves Logged-In Session via `AuthContext` (Priority: P2)

In `examples/fava-repl`, `AuthPrompt` continues to offer one-key `$auth.approve(id)` for challenges matching the currently logged-in session and `$auth.approve_as(id, signer)` for anonymous or non-logged-in account challenges, by binding `AuthPrompt::policy()` through `PreparedAuthPolicy::new(|ctx| ...)` and reading `ctx.session()` instead of relying on the removed `AuthenticationChallenge.signer`.

**Why this priority**: Keeps the interactive NIP-42 REPL workflow, `AuthPromptCard` keyboard approval (`a approve` / `d decline` / `p pass`), and `examples/fava-repl/showcase/nip42-auth/nip42-auth.fava` working end-to-end as a real app consumer of `PreparedAuthPolicy` + `AuthContext::session()`.

**Independent Test**: Run `examples/fava-repl` unit tests, `auth_prompt_scripts` (headless `nip42-auth.fava`), and `nip42_auth_terminal` (real PTY test exercising `AuthPromptCard` and `PoolCard`).

**Acceptance Scenarios**:

1. **Given** `Fava` assembled with `$auth.policy()` and Alice logged in via `$fava.log_in($alice_signer)`, **When** a relay sends an `AUTH` challenge with `account: Some(alice_pk)`, **Then** `$auth.pending` reports `has_signer: true`, `AuthPromptCard` shows `signer ready` with the `a approve` row action, and `$auth.approve(id)` authenticates as Alice.
2. **Given** `Fava` assembled with `$auth.policy()` with Alice logged in and Bob publishing via `.with_session($bob_signer)` (Bob not logged in), **When** a relay challenges with `account: Some(bob_pk)`, **Then** `$auth.pending` reports `has_signer: false`, `AuthPromptCard` shows `needs signer`, `$auth.approve(id)` returns an error leaving the challenge pending, and `$auth.approve_as(id, $bob_signer)` authenticates as Bob.
3. **Given** a single `$auth = AuthPrompt::new()` whose `$auth.policy()` is passed into two distinct `Fava` instances, **When** each `Fava` instance emits a challenge, **Then** each pending challenge resolves its session against the specific `Fava` instance's `AuthContext::session()` that emitted it.

---

### Edge Cases

- **Concurrent `bind_signer` while signing is in flight**: While `signed_event` is awaiting `signer.signature(&event).await`, `Inner.signers` MUST still contain `id` so a concurrent `bind_signer` sees `Entry::Occupied` and does not overwrite or double-bind. Once `signature().await` finishes, `publications.change(id, ...)` persists `sig = Some(...)` (or `update` persists `SignError::Signer`) *before* `Inner.signers.remove(&id)`, and `bind_signer` checks candidate eligibility and inserts into `Inner.signers` atomically under `records` -> `signers` lock ordering so no concurrent `bind_signer` can re-insert a stale signer for an already-signed or stopped publication.
- **Stop during async signing or before `start_delivery()`**: `FavaPublications::stop(id)` MUST remove `id` from `Inner.signers` immediately after marking `stopped = true` and before/alongside cancelling the running task, so both unstarted (`open()` without `start_delivery()`) and in-flight signing publications release their signer promptly.
- **Panic during delivery**: `DeliveryGuard::drop` retains its panic-path removal from `Inner.signers` and `Inner.running`.
- **Two concurrent `Relay::send` calls for the same `EventId`**: When an anonymous send (`account: None`) is followed by a named-account send (`account: Some(alice_pk)`), `Pending.account` upgrades from `None` to `Some(alice_pk)` (`if entry.account.is_none() { entry.account = account; }`); when already `Some`, the first account stays (no signer merging exists).
- **Cancelled `Pending` send on a shared live relay socket**: `Pending` stores only `account: Option<PublicKey>` (`Copy`) and never an `Arc<dyn Signer>`, so a cancelled `Pending` waiting for `OK` on a shared socket cannot retain any signer material.
- **`LiveQuery::with_session(ephemeral_signer)`**: Long-lived `LiveQuery` / `SortedQuery` / `LatestQuery` read queries normalize `.with_session(...)` to `Session::ReadOnly(session.into().public_key())` so a read query never retains a signer across its lifetime while preserving the uniform `.with_session(impl Into<Session>)` API.
- **User logs out while an `AuthPrompt` challenge is pending**: Because `PendingEntry` resolves the signer from `Live<Option<Session>>` at `snapshot()` / `approve(id)` time rather than caching an `Arc<dyn Signer>`, logging out immediately makes `has_signer` false and causes `approve(id)` to fail cleanly instead of signing with a logged-out signer.

### Explicit Non-Goals (Out of Scope)

- **`fava-simple-groups` (`SimpleGroupPublish::publish`)**: Changing `SimpleGroupPublish::publish` to accept `Publishable` or tighten `EventBuilderExt` was NOT confirmed by the user in this turn and is explicitly excluded from this feature (tracked as a separate follow-up).
- **Per-relay publication waiting-state reporting**: Surfacing why an event has not been published yet (e.g., waiting on relay to connect, waiting on NIP-42 authentication) on `PublicationState` / `RelayAnswer` is explicitly deferred by user decision (*"that's an ok trade off until we need it if it simplifies things"*).
- **Removing or renaming `.with_session(impl Into<Session>)`**: `.with_session` remains the uniform session door across `publish`, `subscribe`, `LiveQuery`, and `fava-blossom`.
- **Moving NIP-42 retry/demand escalation out of `fava-relay`**: `fava-relay` continues to own wire `AUTH`, `auth-required:` parking/retry, and `Relay::authentication() -> Live<RelayAuthState>`.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Delete `AuthIdentity` and `AuthenticationChallenge.signer`)**: `fava-relay` MUST remove `AuthIdentity` (and its re-export in `fava-relay` and `fava`) and remove the `signer` field from `AuthenticationChallenge`, leaving `AuthenticationChallenge { pub relay: RelayUrl, pub challenge: String, pub account: Option<PublicKey> }` (deriving `Clone, Debug, PartialEq, Eq`).
- **FR-002 (Account-only `Relay::send` and `ReqOptions`)**:
  - `fava-relay::Relay::send` MUST take `(&self, event: Event, account: Option<PublicKey>) -> SendHandle`.
  - `fava-relay::ReqOptions` MUST replace `pub auth: Option<AuthIdentity>` and `with_auth(AuthIdentity)` with `pub account: Option<PublicKey>` and `pub fn with_account(mut self, account: PublicKey) -> Self`.
  - `fava-relay` MUST remove all `AuthIdentity` signer-merging branches in `relay.rs` (`Pending.account`, `Relay::send`, `maybe_start_deciding`) and `requests.rs` (`Demand` reading `hooks.account` directly, `subscription_account`, `waiting_auth_accounts`, `active_accounts`).
  - `fava-relay` MUST retain zero `Arc<dyn Signer>` values outside the transient `signer.signature(&event)` call in `handle_auth_step` once a policy returns `AuthenticationDecision::Authenticate { signer }`.
- **FR-003 (Delete `bound_signers` and release publication signers immediately after signing)**:
  - `fava-publications` MUST delete `Inner.bound_signers` and all insertions/lookups on it.
  - `fava-publications::start_sends` MUST pass `record.session` (`Option<PublicKey>`) directly to `relay_handle.send(event.clone(), record.session)`.
  - `fava-publications` MUST drop each unsigned publication's `Arc<dyn Signer>` from `Inner.signers` immediately after `signer.signature(&event).await` resolves (after persisting the signed event or recording `SignError::Signer`, and explicitly dropping the local `signer` handle), as well as on `stop(id)`, `finish_delivery(id)`, and `DeliveryGuard::drop` panic cleanup.
  - `fava-publications::bind_signer` MUST remain solely for restored unsigned, unfinished, non-refused publications matching `signer.public_key()`, preserving `Entry::Occupied` while signing is in flight and checking eligibility + inserting atomically under `records` -> `signers` lock order.
- **FR-004 (Strip signer retention from `fava-subscriptions` and `LiveQuery`)**:
  - `fava-subscriptions` MUST project `SubscribeInput.scope` into a private signer-free `SubscriptionScope { uses_relays, uses_routers, work_relays, account }` in `subscribe_with`, dropping the incoming `Scope` (and any `Arc<dyn Signer>`) before spawning the refilter task, and setting `ReqOptions.account = scope.account` via `with_account`.
  - `fava`'s `LiveQuery::with_session` MUST store `Session::ReadOnly(session.into().public_key())` so long-lived read queries never retain a signer.
- **FR-005 (Policy-owned signer resolution in `fava` and `examples/fava-repl`)**:
  - `fava::AcceptUserRelays` MUST resolve its signer solely from `AuthContext::session()` when `Some(Session::Signer(signer))` matches `challenge.account`, falling through (`None`) otherwise.
  - `examples/fava-repl`'s `AuthPrompt::policy(&self)` MUST use `PreparedAuthPolicy::new(|ctx| ...)` with `ctx.session()` so `$auth.approve(id)` and `AuthPromptCard`'s `signer ready` / `a approve` work for the currently logged-in session while non-logged-in and anonymous challenges require `$auth.approve_as(id, signer)`.
- **FR-006 (Update callers, tests, and canonical specifications)**:
  - All in-repository callers and test suites (`fava-relay`, `fava-publications`, `fava-subscriptions`, `fava-relay-pools`, `fava-transport-websocket`, `fava`, `examples/fava-repl`) MUST be updated with zero compatibility shims.
  - Canonical docs and crate specs (`docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/authentication.md`, `docs/specs/publications.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, `docs/specs/scope.md`, crate `README.md`s, and `specs/crates/{fava-relay,fava-publications,fava-subscriptions,fava}/spec.md`) MUST be reconciled before or with the implementation, quoting the user's 2026-12-06 decisions verbatim per `docs/specs/meta/requirements.md` and `docs/specs/meta/documentation.md`.

### Key Entities

- **`AuthenticationChallenge` (`fava-relay`)**: `{ relay: RelayUrl, challenge: String, account: Option<PublicKey> }` — value type carrying no signer.
- **`ReqOptions` (`fava-relay`)**: Carries `pub account: Option<PublicKey>` and `with_account(PublicKey)` in place of `auth: Option<AuthIdentity>` / `with_auth`.
- **`Pending` (`fava-relay`, internal)**: Carries `account: Option<PublicKey>` in place of `auth: Option<AuthIdentity>`.
- **`Inner.signers` (`fava-publications`, internal)**: `Mutex<BTreeMap<PublicationId, Arc<dyn Signer>>>` holding a signer strictly while an unsigned publication awaits or executes `signer.signature(&event).await`, never for pre-signed events and never after signing settles or `stop()`.
- **`SubscriptionScope` (`fava-subscriptions`, internal)**: `{ uses_relays: bool, uses_routers: bool, work_relays: BTreeSet<RelayUrl>, account: Option<PublicKey> }` projected from `Scope` before spawning the subscription refilter task.
- **`BoundAuthPrompt` (`examples/fava-repl`, internal)**: `AuthenticationPolicy` created by `AuthPrompt::policy()` via `PreparedAuthPolicy::new`, pairing `AuthPrompt` with the `Fava` instance's `Live<Option<Session>>`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001 (Zero ephemeral signer retention in `fava-publications`)**: Publishing an unsigned draft with `.with_session(ephemeral)` drops `Weak<LocalSigner>::strong_count()` to `0` immediately after `record.event.sig.is_some()` (even while target relays are offline or unanswered); pre-signed publishes drop to `0` immediately upon `publish()` return; `stop()` and `SignError::Signer` drop to `0` immediately; `bind_signer` retains `0` signers when no unsigned publications match.
- **SC-002 (Zero ephemeral signer retention in `fava-subscriptions`, `fava-relay`, and `LiveQuery`)**: `FavaSubscriptions::subscribe` and `LiveQuery::with_session` drop `Weak<LocalSigner>::strong_count()` to `0` immediately while open; `fava-relay` holds zero `Arc<dyn Signer>` values on `Pending`, `Demand`, `ReqOptions`, or `AuthenticationChallenge`.
- **SC-003 (Zero `AuthIdentity` / `bound_signers` / `challenge.signer` references in code)**: Workspace-wide search confirms `AuthIdentity`, `bound_signers`, `with_auth`, and `AuthenticationChallenge.signer` are completely removed with zero compatibility shims.
- **SC-004 (Net production LOC reduction)**: Production code across `fava-relay`, `fava-publications`, `fava-subscriptions`, and `fava` shrinks by roughly 85–105 LOC while keeping `fava-relay`'s `auth-required:` handling and NIP-42 state machine intact.
- **SC-005 (Full verification green)**: All unit, integration, doc, BDD, headless showcase (`auth_prompt_scripts`), and real PTY (`nip42_auth_terminal`) Bazel test targets across `fava-relay`, `fava-publications`, `fava-subscriptions`, `fava-relay-pools`, `fava-transport-websocket`, `fava`, and `examples/fava-repl` pass with zero warnings.
