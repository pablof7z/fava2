# Phase 0 Research: Remove NIP-42 Signer Prop-Drilling and Bound Signer Retention

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [spec.md](spec.md)

Every decision below was verified directly against the worktree codebase and canonical docs in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/`.

---

## R1. Workspace-Wide Removal of `AuthIdentity` and `AuthenticationChallenge.signer`

- **Decision**: Delete `AuthIdentity` and `AuthenticationChallenge.signer` across `fava-relay`, `fava-publications`, `fava-subscriptions`, and `fava`. Replace them with `account: Option<PublicKey>` on `Relay::send`, `ReqOptions` (`pub account: Option<PublicKey>`, `with_account(PublicKey)`), `Pending`, and `AuthenticationChallenge { relay, challenge, account }`. Read `demand.hooks.account` directly in `fava-relay/src/requests.rs` and remove the redundant `Demand.auth` field.
- **Rationale**:
  - Provenance check (`docs/EXPLICIT_REQUIREMENTS.md:828-837`, `docs/specs/authentication.md:637-646`): the user's settled requirement (2026-09-11) is that the AUTH policy receives the scope's account (`PublicKey`). `AuthIdentity` and `AuthenticationChallenge.signer` were agent decisions (A4–A5) introduced after `fava-accounts` was removed, which in turn forced `Inner.bound_signers` into `fava-publications`.
  - On 2026-12-06 the user explicitly rejected signer prop-drilling (*"propdrilling the signer for the auth is fucking insane! the auth policy should take care of that!!!"*) and chose the simplified workspace-wide route.
  - Deleting `AuthIdentity` removes ~85–105 production LOC across `fava-relay/src/auth.rs` (45 LOC), `fava-relay/src/relay.rs` (signer-upgrading branches in `Relay::send` and `maybe_start_deciding`), `fava-relay/src/requests.rs` (`Demand.auth` and signer-upgrading in `subscription_identity`), `fava-publications/src/lib.rs` (`bound_signers`), `fava-subscriptions/src/lib.rs` (`AuthIdentity` construction), and `fava/src/auth.rs` (`challenge.signer.or_else(...)`).
  - `AuthenticationChallenge` can derive `Clone, Debug, PartialEq, Eq` directly (removing its manual `fmt::Debug`), and `evaluate_policies` passes `challenge.clone()` directly.
  - `fava-relay` now retains zero `Arc<dyn Signer>` values anywhere on `Pending`, `Demand`, `ReqOptions`, `AuthTracker`, or `AuthenticationChallenge` — including on cancelled `Pending` entries waiting for `OK` on shared live sockets (`SendHandle::drop` when `sent_on != 0`). Only `handle_auth_step` transiently calls `signer.signature(&event)` and immediately drops the `Arc<dyn Signer>`, holding only `SignerFuture<Signature>` in `InFlightAuth::Signing` until signing finishes or the socket drops.
- **Alternatives considered**:
  - *Remove `bound_signers` only inside `fava-publications` while keeping `AuthIdentity` in `fava-relay`*: Rejected (~−20 LOC instead of ~−95 LOC) because it leaves `AuthIdentity` and all signer-merging code in `fava-relay` intact while making `challenge.signer` inconsistently `Some` on reads and `None` on writes.
  - *Keep per-publication signers in `Inner.signers` until delivery completes*: Rejected by the user (2026-12-06); signers would stay retained in memory for as long as a target relay is offline or retrying, and prop-drilling for NIP-42 AUTH would remain.

---

## R2. `fava-publications` Signer Lifecycle and `signed_event` vs `bind_signer` Concurrency

- **Decision**:
  1. Delete `Inner.bound_signers` completely (`crates/fava-publications/src/lib.rs:433,561,664,768,1126`).
  2. Pass `record.session` directly in `start_sends`: `relay_handle.send(event.clone(), record.session)`.
  3. Keep `Inner.signers: Mutex<BTreeMap<PublicationId, Arc<dyn Signer>>>` strictly for unsigned publications (`event.sig.is_none()`) awaiting or executing `signer.signature(&event).await`.
  4. In `signed_event`:
     - Clone the signer out of `Inner.signers` via `.get(&id).cloned()` (do **not** `.remove(&id)` before `.await`, so a concurrent `bind_signer` while signing is in flight still observes `Entry::Occupied` and does not overwrite/double-bind).
     - Call `let result = signer.signature(&event).await; drop(signer);` so the local `Arc<dyn Signer>` drops immediately when the future resolves.
     - On `Ok(signature)`: persist `publication.event = Arc::new(event)` via `publications.change(id, ...)` **first**, then remove `id` from `inner.signers`.
     - On `Err(error)`: record `state.signing_error = Some(SignError::Signer(error))` via `publications.update(id, ...)` **first**, then remove `id` from `inner.signers`.
  5. In `bind_signer`: hold `inner.records.lock()` while checking candidate eligibility (`event.sig.is_none() && event.pubkey == author && !stopped && !matches!(signing_error, Some(SignError::Signer(_)))`) and inserting into `inner.signers.lock()` (`Entry::Vacant`), collecting `to_resume: Vec<PublicationId>` and calling `self.resume(id)` after releasing both locks.
  6. In `stop(id)`: after `self.change(id, |p| { p.stopped = true; false })`, remove `id` from `inner.signers` before cancelling the runner token.
  7. Keep `finish_delivery(id)` and `DeliveryGuard::drop` cleanup of `inner.signers` as defense-in-depth for task cancellation (`deliver()` cancelled mid-`signed_event` drops the pinned `signing` future and its local `signer`, and `DeliveryGuard` removes from `inner.signers`) and panics.
- **Rationale**:
  - **Race closed**: Previously, `bind_signer` collected `candidates` under `records.lock()`, dropped `records.lock()`, and then locked `signers.lock()`. If `signed_event` removed `id` from `signers` right after `publications.change` set `sig = Some`, a concurrent `bind_signer` that had already collected `id` before `publications.change` could acquire `signers.lock()` right after removal and re-insert a stale signer for an already-signed (or stopped) publication!
  - **Lock-order safety**: Auditing every `.lock()` site in `crates/fava-publications/src/lib.rs` confirms `records` and `signers` are never nested in `signers` -> `records` order anywhere (`publish`, `finish_delivery`, `signed_event`, `stop` acquire them sequentially, never nested). Nesting `records` -> `signers` (doing only a fast in-memory `BTreeMap` entry check/insert with zero I/O inside `signers.lock()`) has zero deadlock risk and makes eligibility-check + insert atomic against `publications.change` (which acquires `records.lock()`).
  - **Unstarted `stop()` coverage**: When `FavaPublications::open` is used without `start_delivery()`, `finish_delivery` never runs, so removing `id` from `inner.signers` inside `stop(id)` guarantees `weak.strong_count() == 0` even when delivery was never started.
- **Alternatives considered**:
  - *`.remove(&id)` from `Inner.signers` before `signer.signature(&event).await`*: Rejected because a concurrent `bind_signer` during slow remote signing would see `Entry::Vacant` and insert a duplicate signer while signing is already in flight.
  - *Removing `FavaPublications::bind_signer` altogether*: Rejected because `bind_signer` is still required by spec (`docs/specs/publications.md` A40) for restored *unsigned* publications after process restart when `Fava::log_in` provides the author's signer.

---

## R3. `fava-subscriptions` and `LiveQuery` `Scope` / `Session` Retention Audit

- **Decision**:
  1. In `crates/fava-subscriptions/src/lib.rs`, introduce a private struct `SubscriptionScope { uses_relays: bool, uses_routers: bool, work_relays: BTreeSet<RelayUrl>, account: Option<PublicKey> }` projected from `input.scope` at the start of `subscribe_with`, dropping the incoming `Scope` (and any `Arc<dyn Signer>`) immediately before calling `refresh` and spawning the refilter task. Update `refresh` to take `&SubscriptionScope` and set `ReqOptions::with_account(account)` when `scope.account` is `Some`.
  2. In `crates/fava/src/lib.rs` and `crates/fava/src/live_query.rs`, normalize both `SubscribeBuilder::with_session` and `LiveQuery::with_session` to store `Session::ReadOnly(session.into().public_key())` so long-lived `SubscribeBuilder` holders (such as `fava-feed`) and `LiveQuery` / `SortedQuery` / `LatestQuery` pipelines never retain a signer either.
- **Rationale**:
  - Direct inspection of `crates/fava-subscriptions/src/lib.rs:675-690` revealed that `subscribe_with` currently moves `scope: Scope` (which contains `Option<Session>`, holding `Arc<dyn Signer>` for `Session::Signer`) directly into the spawned `tokio::spawn(async move { loop { ... refresh(&current, &scope, ...); } })` task for the entire lifetime of the subscription!
  - Inspection of `refresh` (`crates/fava-subscriptions/src/lib.rs:708-874`) confirms it reads only four facts from `scope`: `uses_relays()`, `uses_routers()`, `work_relays()`, and `session().map(Session::public_key)`. It never signs anything.
  - Direct inspection of `crates/fava/src/live_query.rs:295-297` confirms `LiveQuery` stores `settings: Settings` (which holds `Option<Session>`) for the lifetime of the query so dynamic `flat_map` children inherit it, and never calls `.signer()` anywhere. Normalizing `LiveQuery::with_session` to `Session::ReadOnly(pubkey)` eliminates signer retention on live queries with zero public API change.
  - `SubscribeBuilder::with_session` (`crates/fava/src/lib.rs:846`) normalizes directly to `Session::ReadOnly(session.into().public_key())`, so long-lived `SubscribeBuilder` templates (e.g. held by `fava-feed`) never retain an ephemeral `Arc<dyn Signer>`, and `SubscribeBuilder::flat_map` / `SubscribeBuilder::latest` / `LatestQuery::with_session` inherit read-only sessions automatically (`start_inner` still strips any inherited logged-in `self.ops.session` to read-only).
- **Alternatives considered**:
  - *Leave `scope: Scope` moved into `fava-subscriptions`'s spawned task*: Rejected because any caller passing `.with_session(ephemeral_signer)` to `subscribe()` would silently retain that ephemeral signer for the entire life of the subscription, contradicting the user's rule that non-signing paths never hold signers.
  - *Change `SubscribeInput.scope` type away from `Scope`*: Rejected because `Scope` is the uniform resolved-scope value shared across crates (`docs/specs/scope.md`), and stripping internally inside `subscribe_with` achieves zero retention with zero API churn.

---

## R4. `fava` Facade, `AcceptUserRelays`, UniFFI, and BDD Updates

- **Decision**:
  1. Remove `AuthIdentity` from `crates/fava/src/lib.rs` re-exports (`pub use fava_relay::{ ... }`).
  2. Simplify `AcceptUserRelays::decide` (`crates/fava/src/auth.rs:124-153`): remove `challenge.signer.or_else(...)` and read `self.session.snapshot()` directly, authenticating only when `Some(Session::Signer(signer))` has `signer.public_key() == account` and `challenge.relay` is in the account's cached NIP-65 kind `10002` list.
  3. Update `crates/fava/tests/bdd.rs` and `crates/fava/tests/features/authentication.feature`:
     - Replace the `"caller-signer auth policy"` test helper (`bdd.rs:1700`, which read `challenge.signer`) with explicit policy setups:
       - Scenario 3 (`Multi-account pool splits in place...`, where Alice is logged in and Bob publishes via `.with_session(bob.signer())`): use an app policy that resolves `challenge.account` against the app's known test accounts (Alice and Bob), proving how an app policy supplies a secondary key's signer without prop-drilling.
       - Scenario 4 (`Publishing another author's pre-signed event authenticates as the logged-in session`): use `PreparedAuthPolicy::new(|ctx| ...)` reading `ctx.session()`, proving `AuthContext::session()` authenticates republishing Bob's pre-signed event as Alice.
     - Scenario 5 (`Logged-out AUTH challenge...`): remove `has_signer` from `ObservedChallenge` and update the assertion wording (`"the policy observed no account, logged alice in, authenticated as alice, and delivered the note"`).
  4. UniFFI (`crates/fava/src/uniffi.rs`): zero changes required — verified `AuthIdentity` and `AuthenticationChallenge` are not exposed over UniFFI (`PreparedAuthPolicy::accept_user_relays()` and `PreparedAuthPolicy::decline()` are unaffected).
- **Rationale**: Keeps `AcceptUserRelays` focused on the logged-in session via `AuthContext::session()`, keeps `fava` re-exports aligned with `fava-relay`, and ensures every BDD scenario tests the real policy-owned signer model rather than prop-drilled signers.
- **Alternatives considered**:
  - *None — direct consequence of deleting `AuthIdentity` and `AuthenticationChallenge.signer`.*

---

## R5. `examples/fava-repl` `AuthPrompt`, Showcase, and Terminal PTY Test

- **Decision**:
  1. In `examples/fava-repl/modules/auth_prompt/prompt.rs`:
     - Change `AuthPrompt::policy(&self)` from `PreparedAuthPolicy::from_arc(Arc::new(self.clone()))` to `PreparedAuthPolicy::new(move |ctx| BoundAuthPrompt { prompt: prompt.clone(), session: ctx.session() })`.
     - Replace `PendingEntry.signer: Option<Arc<dyn Signer>>` with `PendingEntry.session: Option<Live<Option<Session>>>` (from the `BoundAuthPrompt` that received the challenge).
     - Resolve a matching signer on demand via a helper `resolve_signer(account: Option<PublicKey>, session: Option<&Live<Option<Session>>>) -> Option<Arc<dyn Signer>>` (matching `Some(Session::Signer(s))` with `s.public_key() == account`):
       - Used in `PendingEntry::snapshot()` to compute `has_signer: bool`.
       - Used in `AuthPrompt::approve(id)` to obtain the signer at approval time (returning the existing `approve_as` error without removing the entry if `None`).
     - Update `AuthPrompt::decide` (or `BoundAuthPrompt::decide` + `AuthPrompt::decide_with_session`) and unit test helper `test_prompt()` (`modules/auth_prompt/mod.rs:24`, `src/app.rs:3521`) to accept an optional `Live<Option<Session>>` (or `Value<Option<Session>>`) so unit tests in `prompt.rs`, `card.rs`, and `app.rs` test both logged-in (`has_signer == true`) and logged-out/mismatched (`has_signer == false`) challenges cleanly.
     - Note on card reactivity: `AuthPromptObject::watch` and `AuthPromptCard::changes` currently watch `revision_live()`; also watching `session` changes isn't required for `AuthPrompt::new()` before `policy()` is built, and `$auth.approve(id)` checks live `session.snapshot()` directly so a user who logs out before approving can never sign with a stale signer.
  2. `examples/fava-repl/showcase/nip42-auth/nip42-auth.fava`: **zero changes needed**! Audited all 8 sections:
     - Sections 1, 2, 3, 5, 6: Alice is logged in and challenges arrive with `account == Some($alice)` -> `BoundAuthPrompt` resolves Alice via `ctx.session()` -> `$auth.approve(...)` and `has_signer == true` work verbatim.
     - Section 4: Alice is logged in, Bob publishes with `.with_session($bob_signer)` -> line 189 ALREADY uses `$auth.approve_as($id_bob, $bob_signer)`.
     - Section 7: Logged out (`account == null`, `has_signer == false`) -> `$auth.approve` fails cleanly and `$auth.approve_as($id_anon, $alice_signer)` succeeds.
     - Section 8: Zero kind `22242` cache leakage -> unchanged.
  3. `examples/fava-repl/tests/nip42-auth-terminal.py` (`exercise_interactive_cards`, lines 181–202):
     - Challenge #1 (Alice logged in, `require-read`): still shows `signer ready` and is still approved via keyboard `a` (`approve_top_challenge_via_card(terminal, 1)`).
     - Challenge #2 (mixed Alice+Bob on `$r_split`): still shows `needs signer` and is still passed via keyboard `p`.
     - Challenge #3 (Bob's non-logged-in `.with_session($bob_signer)` publish on `$r_split`): previously showed `signer ready` only because `fava-publications` prop-drilled Bob's signer! Under the new model, Alice is logged in (not Bob), so challenge #3 shows `needs signer` and is approved via `$auth.approve_as(3, $bob_signer)` (matching `nip42-auth.fava` line 189). Update lines 197–201 of `nip42-auth-terminal.py` accordingly.
- **Rationale**: Preserves the full `$auth.approve(id)` UX for the logged-in user, supports reusing one `$auth.policy()` across multiple `Fava` instances (`examples/fava-repl/src/app.rs:3506-3508`), avoids caching a stale `Arc<dyn Signer>` inside `PendingEntry`, and verifies the exact real-world boundary where a non-logged-in secondary key uses `approve_as`.
- **Alternatives considered**:
  - *Store `Option<Live<Option<Session>>>` directly on `AuthPrompt`'s shared state*: Rejected because one `$auth.policy()` can be passed to two `Fava` instances (`app.rs:3506-3508`); binding `session` per `BoundAuthPrompt` / `PendingEntry` gives each `Fava` instance its own session cleanly without overwriting.

---

## R6. Remaining Workspace Call Sites (`fava-relay-pools`, `fava-transport-websocket`)

- **Decision**:
  - `crates/fava-relay-pools/src/lib.rs`: Update test helper `ApproveCallerSigner` (lines 570–583) to hold `alice_signer` (checking `challenge.account == Some(alice_pk)`) and update line 627 from `ungrouped().with_auth(AuthIdentity::with_signer(...))` to `ungrouped().with_account(alice_pk)`. Zero production changes in `fava-relay-pools`.
  - `crates/fava-transport-websocket/src/lib.rs`: Update test helper `GatedApprovePolicy` (lines 131–150) to hold `signer: Arc<dyn Signer>` (matching `challenge.account == Some(signer.public_key())`), update line 378 from `.with_auth(AuthIdentity::with_signer(...))` to `.with_account(account.public_key())`, and line 502 from `Some(AuthIdentity::with_signer(...))` to `Some(account.public_key())`. Zero production changes in `fava-transport-websocket`.
- **Rationale**: Verified via full-workspace grep that neither crate references `AuthIdentity` or `challenge.signer` in production code — only in their NIP-42 integration tests.
- **Alternatives considered**: None.

---

## R7. Canonical Spec & Documentation Reconciliation Targets

- **Decision**: Reconcile the following canonical docs and crate specs before or alongside implementation, adhering strictly to `docs/specs/meta/requirements.md` and `docs/specs/meta/documentation.md`:
  1. `docs/EXPLICIT_REQUIREMENTS.md`:
     - Under `## Authentication`: record the user's 2026-12-06 rulings — no signer prop-drilling for NIP-42 AUTH (`AuthenticationPolicy` obtains the signer; operations pass account only), and accepting the trade-off that apps cannot inspect per-relay publication waiting reasons (connecting vs waiting on auth) for now to keep the design simple.
     - Under `## fava-publications`: record the user's 2026-12-06 ruling — once a signature is obtained, `fava-publications` should not retain the signer anymore (following NDK / `rust-nostr` separation between signing and NIP-42 auth).
  2. `docs/specs/authentication.md`:
     - `Requested`: quote the user's 2026-12-06 words verbatim with timestamp/session context.
     - `A4`: remove `"challenge.signer"` reference; state the policy supplies the signer (e.g. from `AuthContext::session()`, app key storage, or interactive sign-in).
     - `A5`: remove `signer` from `AuthenticationChallenge` (carries `relay`, `challenge`, `account` only).
     - `A18`: note the 2026-12-06 confirmation of the trade-off that `PublicationState` / `Req` do not surface auth-waiting reasons.
     - `A19`: remove `AuthIdentity` from `fava-relay`'s owned types; state `fava-subscriptions` and `fava-publications` forward acting account (`Option<PublicKey>`) only, never signers.
     - `Design`: update challenge fields and forwarding description to match A4/A5/A19.
  3. `docs/specs/publications.md`:
     - `Requested`: quote the user's 2026-12-06 words verbatim.
     - `A37`: state that the per-publication signer is dropped immediately after `Signer::signature(&event)` resolves (as well as on `stop`), and pre-signed events never retain a signer.
     - `A40`: clarify `bind_signer` binds only to restored unsigned, unfinished, non-refused publications (no account-wide `bound_signers` cache).
     - `A41`: state `PublicationRecord.session: Option<PublicKey>` is forwarded directly to `Relay::send(event, record.session)` (account only, no signer).
  4. `docs/specs/relays.md`:
     - `A16`, `A66`/NIP-42 sections, `Design`, and code examples (`:1378, :1391, :1416, :1923, :1926, :2006`): replace `AuthIdentity` and `ReqOptions::with_auth` with `Option<PublicKey>` and `ReqOptions::with_account(PublicKey)`.
  5. `docs/specs/fava.md`:
     - Remove `AuthIdentity` from `fava` re-export lists (`:1661-1662, :1845-1846`) and confirm `AcceptUserRelays` resolves its signer solely via `AuthContext::session()`.
  6. `docs/specs/scope.md`:
     - Note that neither `fava-publications` (post-signing) nor `fava-subscriptions` / `LiveQuery` retains a scope's `Arc<dyn Signer>`.
  7. Crate `README.md`s & `specs/crates/` specs:
     - `crates/fava-relay/README.md`, `crates/fava-publications/README.md`, `crates/fava-subscriptions/README.md`, `crates/fava/README.md`.
     - `specs/crates/fava-relay/spec.md` (`:21, :312-313, :348`), `specs/crates/fava-publications/spec.md`, `specs/crates/fava-subscriptions/spec.md`, `specs/crates/fava/spec.md`.
- **Rationale**: `AGENTS.md` and `.specify/memory/constitution.md` require reconciling canonical specs before or with material product changes and quoting the user's exact words in the ledger and affected specs.
- **Alternatives considered**: None.

---

## R8. Bazel Verification Targets

Verified exact `BUILD.bazel` targets in the worktree:
- `//crates/fava-relay:tests`, `//crates/fava-relay:integration`, `//crates/fava-relay:bdd`, `//crates/fava-relay:doc`
- `//crates/fava-publications:tests`, `//crates/fava-publications:bdd`, `//crates/fava-publications:doc`
- `//crates/fava-subscriptions:tests`, `//crates/fava-subscriptions:bdd`, `//crates/fava-subscriptions:doc`
- `//crates/fava-relay-pools:tests`, `//crates/fava-relay-pools:bdd`, `//crates/fava-relay-pools:doc`
- `//crates/fava-transport-websocket:tests`, `//crates/fava-transport-websocket:bdd`, `//crates/fava-transport-websocket:doc`
- `//crates/fava:tests`, `//crates/fava:scoped-sdk`, `//crates/fava:bdd`, `//crates/fava:doc`
- `//examples/fava-repl:tests`, `//examples/fava-repl:auth_prompt_scripts`, `//examples/fava-repl:nip42_auth_terminal`
