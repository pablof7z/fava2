# Implementation Plan: Remove NIP-42 Signer Prop-Drilling and Bound Signer Retention

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

**Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md), [Contracts](contracts/), [Quickstart](quickstart.md)

## Summary

Remove NIP-42 signer prop-drilling workspace-wide and eliminate ephemeral signer retention across `fava-relay`, `fava-publications`, `fava-subscriptions`, `fava`, and `examples/fava-repl`, shrinking production code by ~85–105 LOC with zero new dependencies:

1. **`fava-relay`**: Delete `AuthIdentity` and `AuthenticationChallenge.signer` (deriving `Clone, Debug, PartialEq, Eq` on `AuthenticationChallenge { relay, challenge, account }`); change `Relay::send(event, account: Option<PublicKey>)` and `ReqOptions { account: Option<PublicKey> }` / `with_account(PublicKey)`; delete `Demand.auth` (read `demand.hooks.account`) and all signer-upgrading branches in `relay.rs` and `requests.rs`; keep wire `AUTH` and `auth-required:` parking/retry inside `fava-relay`.
2. **`fava-publications`**: Delete `Inner.bound_signers`; pass `record.session` directly to `Relay::send`; drop each unsigned publication's `Arc<dyn Signer>` from `Inner.signers` immediately after `signer.signature(&event).await` resolves (after persisting `sig = Some` or `SignError::Signer`, while keeping `Entry::Occupied` during `.await`), as well as on `stop()`, `finish_delivery()`, and `DeliveryGuard::drop` panic cleanup; keep `bind_signer` strictly for restored unsigned publications with atomic `records` -> `signers` lock ordering.
3. **`fava-subscriptions` & `fava`**: Project `SubscribeInput.scope` into a private signer-free `SubscriptionScope` in `fava-subscriptions` before spawning the refilter task and pass `scope.account` via `ReqOptions::with_account`; normalize `SubscribeBuilder::with_session` and `LiveQuery::with_session` to `Session::ReadOnly(pubkey)`; drop the `AuthIdentity` re-export in `fava`; simplify `AcceptUserRelays` to read `AuthContext::session()` directly.
4. **Callers, `examples/fava-repl`, & canonical specs**: Update tests in `fava-relay-pools`, `fava-transport-websocket`, `fava-relay`, `fava-publications`, `fava-subscriptions`, and `fava` (including new `Weak<LocalSigner>` release assertions); rewire `AuthPrompt::policy()` through `PreparedAuthPolicy::new(|ctx| ...)` using `ctx.session()` and update `examples/fava-repl/tests/nip42-auth-terminal.py` for non-logged-in Bob's `approve_as`; reconcile `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/{authentication,publications,relays,fava,scope}.md`, crate `README.md`s, and `specs/crates/*/spec.md`.

Out of scope (not confirmed by the user in this turn): `fava-simple-groups` (`SimpleGroupPublish::publish`) and per-relay publication waiting-state reporting.

## Technical Context

**Language/Version**: Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace; Python 3 for real-PTY terminal E2E test (`examples/fava-repl/tests/nip42-auth-terminal.py`).

**Primary Dependencies**: Zero new crates, zero new Cargo/Bazel dependency edges (`fava-primitives`, `fava-signer`, `fava-scope`, `fava-live`, `tokio` already present).

**Storage**: N/A (zero persistence or schema changes; `PublicationRecord` keeps `session: Option<PublicKey>` unchanged).

**Testing**: `tools/bazelw test` across `fava-relay`, `fava-publications`, `fava-subscriptions`, `fava-relay-pools`, `fava-transport-websocket`, `fava`, and `examples/fava-repl` (unit, integration, doc, Cucumber BDD, headless `nip42-auth.fava` showcase, and real-PTY `nip42_auth_terminal`).

**Target Platform**: Cross-platform Rust library workspace + Swift/UniFFI bindings (`--features uniffi`, zero UniFFI API changes).

**Performance Goals**: Immediate signer memory release (`Weak::strong_count() == 0`) upon signing completion in `fava-publications` and immediately on call in `fava-subscriptions` / `LiveQuery`; zero `Arc` clones of signers in `fava-relay` hot paths (`Relay::send`, `Requests::place`, `maybe_start_deciding`).

**Constraints**:
- Clean break with zero compatibility shims or aliases (`AGENTS.md`, Constitution Principle V).
- Preserve `fava-relay`'s wire NIP-42 `AUTH` and `auth-required:` parking/retry ownership.
- Preserve `FavaPublications::bind_signer` concurrency safety while async signing is in flight and strict `records` -> `signers` lock ordering.
- Do not fold unapproved `fava-simple-groups` API changes into this branch.
- Reconcile canonical specs (`docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/`) before or alongside implementation, quoting the user's 2026-12-06 words verbatim.

**Scale/Scope**: Surgical deletion and simplification across 4 core crates (`fava-relay`, `fava-publications`, `fava-subscriptions`, `fava`), 2 test-only crate updates (`fava-relay-pools`, `fava-transport-websocket`), 1 REPL module + PTY test (`examples/fava-repl`), and canonical docs/specs (~−85 to −105 net production LOC).

## Constitution Check

*GATE: Evaluated before Phase 0 research and re-checked after Phase 1 design.*

### Pre-Design Gate (Before Phase 0)

| Principle | Gate Check |
|---|---|
| **I. Human Decisions Govern Behavior** | Serves the user's 2026-12-06 rulings: drop signers once a signature is obtained (like NDK/`rust-nostr`), remove signer prop-drilling for NIP-42 AUTH so the auth policy obtains the signer, accept the trade-off of not exposing per-relay publication waiting reasons for now, and exclude unconfirmed `fava-simple-groups` changes. |
| **II. One Owner per Concern** | `fava-publications` owns signing unsigned publications and drops the signer once signed; `fava-relay` owns wire NIP-42 `AUTH` and `auth-required:` parking/retry; `AuthenticationPolicy` owns obtaining the signer to authenticate with; `fava-subscriptions` owns relay read demand and holds no signers. |
| **III. One Way to Do a Thing** | Eliminates the dual signer-supply path (`challenge.signer` prop-drilling vs `AuthContext::session()` / policy lookup). Every auth policy resolves its signer the same way; `.with_session(impl Into<Session>)` remains the single session door across builders. |
| **IV. Build the Smallest Sound Design** | Deletes `AuthIdentity`, `Inner.bound_signers`, `AuthenticationChallenge.signer`, `Demand.auth`, and all signer-merging branches (~−85 to −105 prod LOC), with zero new dependencies and zero new public abstractions. |
| **V. Prefer Clean Breaks to Technical Debt** | Updates all in-repository callers, tests, REPL modules, and canonical specs in the same change with zero compatibility shims or deprecated aliases. |

**Pre-Design Gate Result**: PASS.

### Post-Design Re-Check (After Phase 1 Design & Contracts)

| Principle | Post-Design Verification |
|---|---|
| **I. Human Decisions Govern Behavior** | Verified every contract and non-goal matches the user's 2026-12-06 decisions (`fava-simple-groups` excluded; waiting-state reporting deferred; `fava-relay` keeps `auth-required:` handling). |
| **II. One Owner per Concern** | Verified in `data-model.md`: `fava-relay` retains zero signers outside transient `InFlightAuth::Signing`; `fava-publications` retains a signer only while an unsigned event is pending/signing and coordinates `records` -> `signers` -> `running` lock order across `bind_signer`, `update_inner`, `finish_delivery`, and `DeliveryGuard::drop`; `fava-subscriptions` strips `Scope` to `SubscriptionScope` before spawning; `SubscribeBuilder` and `LiveQuery` normalize to `Session::ReadOnly`; `AuthPrompt` binds `ctx.session()` per `Fava` instance via `PreparedAuthPolicy::new`. |
| **III. One Way to Do a Thing** | Verified `Relay::send(event, Option<PublicKey>)` and `ReqOptions::with_account(PublicKey)` match `FavaRelayPools::relay(url, Option<PublicKey>)` and `Relay::account_match(Option<PublicKey>)`; both `AcceptUserRelays` and REPL `AuthPrompt` read `AuthContext::session()` identically. |
| **IV. Build the Smallest Sound Design** | Verified zero new crates, zero new dependencies, zero UniFFI changes, `nip42-auth.fava` showcase runs unchanged, and total production LOC drops across all 4 core crates. |
| **V. Prefer Clean Breaks to Technical Debt** | Confirmed zero shims, zero deprecated wrappers, and complete spec reconciliation list covering `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/`, crate `README.md`s, and `specs/crates/`. |

**Post-Design Gate Result**: PASS.

## Project Structure

### Documentation (this feature)

```text
specs/021-remove-signer-propdrilling/
├── spec.md                           # Feature specification (user stories, FRs, non-goals, success criteria)
├── plan.md                           # This file (Phase 0 + Phase 1 implementation plan)
├── research.md                       # Phase 0 research decisions, concurrency & retention audit, Bazel targets
├── data-model.md                     # Removed/modified entities, signer lifecycle state machine, lock ordering
├── quickstart.md                     # Runnable Bazel verification commands & end-to-end validation scenarios
├── contracts/
│   ├── fava-relay.md                 # fava-relay public NIP-42 & operation API contract
│   ├── fava-publications.md          # fava-publications & fava-subscriptions signer lifecycle contract
│   └── fava-auth-and-repl.md         # fava auth policies, LiveQuery, and fava-repl AuthPrompt contract
└── tasks.md                          # Phase 2 output (/speckit-tasks — NOT created by /speckit-plan)
```

### Source Code (repository root)

```text
crates/
├── fava-relay/
│   ├── README.md                     # Update Relay::send(event, Option<PublicKey>), ReqOptions.account, AuthenticationChallenge
│   ├── src/
│   │   ├── lib.rs                    # Remove AuthIdentity re-export
│   │   ├── auth.rs                   # Delete AuthIdentity; remove AuthenticationChallenge.signer; derive Debug/Eq; simplify evaluate_policies
│   │   ├── relay.rs                  # ReqOptions.account + with_account; Pending.account; Relay::send(event, Option<PublicKey>); simplify maybe_start_deciding
│   │   └── requests.rs               # Remove Demand.auth; read hooks.account; subscription_account / waiting_auth_accounts / active_accounts
│   └── tests/
│       ├── relay.rs                  # Update NIP-42 tests to with_account / Option<PublicKey> and policy-held signers
│       └── bdd.rs                    # Update NIP-42 BDD step bindings to with_account / Option<PublicKey>
├── fava-publications/
│   ├── README.md                     # Document immediate post-signing & stop() signer release; bind_signer for restored unsigned only
│   └── src/lib.rs                    # Delete bound_signers; pass record.session to Relay::send; drop signer in signed_event & stop(); atomic bind_signer; update NIP-42 tests + add Weak<LocalSigner> retention tests
├── fava-subscriptions/
│   ├── README.md                     # Document account-only forwarding and zero signer retention
│   └── src/lib.rs                    # Add SubscriptionScope projection; drop Scope before spawn; pass options.with_account; update NIP-42 tests + add Weak<LocalSigner> retention test
├── fava-relay-pools/
│   └── src/lib.rs                    # Test-only update: ApproveCallerSigner + .with_account(alice_pk)
├── fava-transport-websocket/
│   └── src/lib.rs                    # Test-only update: GatedApprovePolicy + .with_account + Some(account.public_key())
└── fava/
    ├── README.md                     # Note policy-owned signer resolution and immediate post-signing release
    ├── src/
    │   ├── lib.rs                    # Remove AuthIdentity re-export; add end-to-end ephemeral signer release test
    │   ├── auth.rs                   # Simplify AcceptUserRelays::decide to read AuthContext::session() directly; update tests
    │   └── live_query.rs             # Normalize LiveQuery::with_session to Session::ReadOnly(pubkey); add retention test
    └── tests/
        ├── features/authentication.feature  # Update wording for policy-owned signers & account-only logged-out observation
        └── bdd.rs                    # Update auth policy steps (ctx.session() & multi-account test policy; drop ObservedChallenge.has_signer)

examples/
└── fava-repl/
    ├── modules/auth_prompt/
    │   ├── mod.rs                    # Update test_prompt() and approve doc string
    │   ├── prompt.rs                 # BoundAuthPrompt via PreparedAuthPolicy::new(|ctx| ...); live ctx.session() lookup; update unit tests
    │   └── card.rs                   # Update unit tests for session-backed AuthPrompt
    ├── src/app.rs                    # Update auth_prompt_wait_and_decision_methods_work_in_scripts test
    └── tests/nip42-auth-terminal.py  # Update challenge #3 (non-logged-in Bob) to approve_as(3, $bob_signer)

docs/ & specs/crates/
├── docs/EXPLICIT_REQUIREMENTS.md     # Record 2026-12-06 user rulings under Authentication & fava-publications
├── docs/specs/authentication.md      # Quote 2026-12-06 words; update A4, A5, A18, A19, Design
├── docs/specs/publications.md        # Quote 2026-12-06 words; update A37, A40, A41, Design
├── docs/specs/relays.md              # Replace AuthIdentity & with_auth with Option<PublicKey> & with_account
├── docs/specs/fava.md                # Remove AuthIdentity from re-exports; confirm AcceptUserRelays uses AuthContext::session()
├── docs/specs/scope.md               # Note zero post-signing / subscription / LiveQuery signer retention
└── specs/crates/
    ├── fava-relay/spec.md
    ├── fava-publications/spec.md
    ├── fava-subscriptions/spec.md
    └── fava/spec.md
```

**Structure Decision**: Strictly confined to existing crates, one REPL module and its PTY test, and canonical documentation/specs. Zero new crates, zero new dependencies, zero `fava-simple-groups` changes, zero UniFFI changes.

---

## Architecture & Change Plan by Crate

### 1. `fava-relay` (`crates/fava-relay/`)
- **`src/auth.rs`**:
  - Delete `AuthIdentity` (struct, `read_only`, `with_signer`, `Debug`).
  - Remove `pub signer: Option<Arc<dyn Signer>>` from `AuthenticationChallenge`; replace manual `fmt::Debug` with `#[derive(Clone, Debug, PartialEq, Eq)]`.
  - Simplify `evaluate_policies` to call `policy.decide(challenge.clone()).await`.
- **`src/lib.rs`**:
  - Remove `AuthIdentity` from `pub use auth::{ ... }`.
- **`src/relay.rs`**:
  - Replace `ReqOptions.auth: Option<AuthIdentity>` with `pub account: Option<PublicKey>` and `ReqOptions::with_auth` with `pub fn with_account(mut self, account: PublicKey) -> Self`.
  - Replace `Pending.auth: Option<AuthIdentity>` with `account: Option<PublicKey>`.
  - Change `Relay::send(&self, event: Event, account: Option<PublicKey>) -> SendHandle`; simplify merge to `if entry.account.is_none() { entry.account = account; }`.
  - Simplify `maybe_start_deciding`: replace `AuthIdentity` signer-upgrading in both Priority 1 (`waiting_named: Option<PublicKey>`) and Priority 2 (`unanimous: Option<PublicKey>`) with plain `PublicKey` equality checks; construct `AuthenticationChallenge { relay, challenge, account: for_account }`.
  - Update `fail_waiting_work` filter to compare `entry.account == expected`.
- **`src/requests.rs`**:
  - Delete `Demand.auth` (and `use crate::auth::AuthIdentity`).
  - Rename/simplify `subscription_identity` -> `subscription_account(&self, id: u64) -> Option<PublicKey>`, reading `demand.hooks.account` directly.
  - Rename/simplify `waiting_auth_identities` -> `waiting_auth_accounts(&self) -> Vec<Option<PublicKey>>` and `active_identities` -> `active_accounts(&self) -> Vec<PublicKey>`.
- **`tests/relay.rs` & `tests/bdd.rs`**:
  - Replace `AuthIdentity::with_signer(...)` / `with_auth(...)` with `with_account(pk)` / `Some(pk)` and have test policies hold their own test signers (asserting `challenge.account`).

### 2. `fava-publications` (`crates/fava-publications/`)
- **`src/lib.rs`**:
  - Delete `Inner.bound_signers` field, initialization, `bind_signer` insert, `publish` insert, and `start_sends` lookup; remove `AuthIdentity` import.
  - In `start_sends`: call `relay_handle.send(event.clone(), record.session)`.
  - In `signed_event`:
    - Keep `.get(&id).cloned()` before `signer.signature(&event).await` so `Inner.signers` stays `Entry::Occupied` while signing is in flight.
    - Call `let result = signer.signature(&event).await; drop(signer);`.
    - On `Ok(signature)`: persist `publication.event = Arc::new(event)` via `publications.change(id, ...)` first, then remove `id` from `inner.signers`.
    - On `Err(error)`: record `state.signing_error = Some(SignError::Signer(error))` via `publications.update(id, ...)` first, then remove `id` from `inner.signers`.
  - In `bind_signer`: acquire `records.lock()` then `signers.lock()` (strict `records` -> `signers` lock order) to atomically check candidate eligibility and insert into `Entry::Vacant(id)`, collect `to_resume`, drop both locks, and call `self.resume(id)` for each.
  - In `stop`: after setting `publication.stopped = true` via `self.change`, remove `id` from `inner.signers` before cancelling `running`.
  - Update existing NIP-42 unit tests (`publish_authenticates_with_acting_session_signer_including_republish_of_presigned_event`, `restored_presigned_publication_forwards_session_account_for_auth`, `publish_records_refused_when_auth_policy_declines_or_relay_rejects_auth`).
  - Add new `Weak<LocalSigner>` release tests: post-signing release while relay delivery is still pending/offline, pre-signed immediate release, `stop()` release with and without `start_delivery()`, `SignError::Signer` immediate release, and concurrent `bind_signer` during in-flight signing.

### 3. `fava-subscriptions` (`crates/fava-subscriptions/`)
- **`src/lib.rs`**:
  - Remove `AuthIdentity` import.
  - Add private `SubscriptionScope { uses_relays: bool, uses_routers: bool, work_relays: BTreeSet<RelayUrl>, account: Option<PublicKey> }` with `from_scope(&Scope)`.
  - In `subscribe_with`: project `let scope = SubscriptionScope::from_scope(&scope);` immediately so the input `Scope` (and any `Arc<dyn Signer>`) drops before the initial `refresh` returns and before spawning the refilter task.
  - In `refresh`: take `&SubscriptionScope`, pass `scope.account` to `relay_for(&relay, scope.account)`, and apply `if let Some(account) = scope.account { options = options.with_account(account); }`.
  - Update NIP-42 unit tests (`subscription_with_signer_session_authenticates_on_auth_required_and_receives_events_and_eose`, `subscription_forwards_read_only_and_anonymous_auth_identity`) and add a `Weak<LocalSigner>` retention test verifying `strong_count() == 0` while the subscription remains open.

### 4. `fava-relay-pools` & `fava-transport-websocket` (tests only)
- **`crates/fava-relay-pools/src/lib.rs`**: update `ApproveCallerSigner` to carry `alice_signer` and use `ungrouped().with_account(alice_pk)`.
- **`crates/fava-transport-websocket/src/lib.rs`**: update `GatedApprovePolicy` to carry `signer: Arc<dyn Signer>` and update `.with_auth(...)` / `relay.send(..., Some(AuthIdentity::...))` to `.with_account(account.public_key())` / `Some(account.public_key())`.

### 5. `fava` (`crates/fava/`)
- **`src/lib.rs`**: remove `AuthIdentity` from `pub use fava_relay::{ ... }`; normalize `SubscribeBuilder::with_session` to `Session::ReadOnly(session.into().public_key())` and add a `Weak<LocalSigner>` builder retention test; add end-to-end test proving `Fava` with a logged-in daemon signer + per-publish `.with_session(ephemeral)` releases `Weak<LocalSigner>` immediately after signing while daemon stays logged in.
- **`src/auth.rs`**: simplify `AcceptUserRelays::decide` to read `self.session.snapshot()` directly (removing `challenge.signer.or_else(...)`); remove `signer: None` from unit test `AuthenticationChallenge` literals.
- **`src/live_query.rs`**: in `LiveQuery::with_session`, store `Session::ReadOnly(session.into().public_key())`; add `Weak<LocalSigner>` unit test proving a running `LiveQuery::with_session(ephemeral)` holds zero strong refs to the ephemeral signer.
- **`tests/features/authentication.feature` & `tests/bdd.rs`**: replace `"caller-signer auth policy"` step with explicit policy-owned signers (`ctx.session()` for scenario 4; multi-account app policy for scenario 3) and remove `has_signer` from `ObservedChallenge` in scenario 5.

### 6. `examples/fava-repl`
- **`modules/auth_prompt/prompt.rs`**:
  - Introduce private `BoundAuthPrompt { prompt: AuthPrompt, session: Live<Option<Session>> }` implementing `AuthenticationPolicy`, returned by `AuthPrompt::policy(&self)` via `PreparedAuthPolicy::new`.
  - Replace `PendingEntry.signer` with `PendingEntry.session: Option<Live<Option<Session>>>` and compute `has_signer` / resolve `approve(id)` live via `resolve_signer(entry.account, entry.session.as_ref())`.
  - Update unit tests in `prompt.rs`, `card.rs`, `mod.rs`, and `src/app.rs`.
- **`showcase/nip42-auth/nip42-auth.fava`**: verify runs green unchanged via `//examples/fava-repl:auth_prompt_scripts`.
- **`tests/nip42-auth-terminal.py`**: update `exercise_interactive_cards` challenge #3 (non-logged-in Bob publish on `$r_split`) from keyboard `a` (`signer ready`) to `$auth.approve_as(3, $bob_signer)` (`needs signer`), keeping keyboard `a` verified on challenge #1 (logged-in Alice) and keyboard `p` verified on challenge #2 (mixed identity).

### 7. Canonical Docs & Crate Specs Reconciliation
- Update `docs/EXPLICIT_REQUIREMENTS.md` (`## Authentication` and `## fava-publications`) with verbatim 2026-12-06 user quotes and decisions.
- Reconcile `docs/specs/authentication.md`, `docs/specs/publications.md`, `docs/specs/relays.md`, `docs/specs/fava.md`, and `docs/specs/scope.md`.
- Update `crates/{fava-relay,fava-publications,fava-subscriptions,fava}/README.md` and `specs/crates/{fava-relay,fava-publications,fava-subscriptions,fava}/spec.md`.

## Complexity Tracking

No Constitution Check violations. This feature reduces complexity and production LOC across all four core crates.
