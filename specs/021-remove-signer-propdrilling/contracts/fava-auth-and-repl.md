# Contract: `fava` Auth Policies, `LiveQuery`, and `examples/fava-repl` `AuthPrompt`

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Spec**: [../spec.md](../spec.md)

## 1. `fava` Crate (`crates/fava/`)

### Re-exports (`crates/fava/src/lib.rs`)

- Removed: `AuthIdentity`.
- Kept: `AcceptUserRelays`, `AuthContext`, `PreparedAuthPolicy`, `AuthenticationChallenge`, `AuthenticationDecision`, `AuthenticationDecisionFuture`, `AuthenticationPolicy`, `Decline`, `RelayAuthState`.

### `AcceptUserRelays` (`crates/fava/src/auth.rs`)

- Constructed via `AcceptUserRelays::prepare() -> PreparedAuthPolicy`, retaining `observations: FavaObservations` and `session: Live<Option<Session>>` from `AuthContext`.
- On `decide(challenge)`:
  1. Requires `let account = challenge.account?;` (anonymous challenges fall through with `None`).
  2. Resolves signer strictly from `self.session.snapshot()`:
     ```rust
     let signer = match session.snapshot().as_ref() {
         Some(Session::Signer(signer)) if signer.public_key() == account => {
             Some(Arc::clone(signer))
         }
         _ => None,
     }?;
     ```
  3. Queries cached NIP-65 kind `10002` for `account`; if `challenge.relay` is listed (`r` tag unmarked, `read`, or `write`, canonicalized), returns `Some(AuthenticationDecision::Authenticate { signer })`, else `None`.
- **Behavioral consequence for non-logged-in overrides**: An operation invoked with `.with_session(bob_signer)` while Alice (or nobody) is logged in receives `challenge.account == Some(bob_pk)`. `AcceptUserRelays` falls through (`None`) instead of authenticating as Bob; an app that wants automatic NIP-42 AUTH for secondary/ephemeral keys installs its own `AuthenticationPolicy` that resolves those signers.

### `LiveQuery::with_session` (`crates/fava/src/live_query.rs`)

- Signature unchanged: `pub fn with_session(self, session: impl Into<Session>) -> Self`.
- Stores `Session::ReadOnly(session.into().public_key())` in `settings.session`, so long-lived `LiveQuery`, `SortedQuery`, and `LatestQuery` objects never retain an `Arc<dyn Signer>`.

### UniFFI (`crates/fava/src/uniffi.rs`)

- Zero changes required; `AuthIdentity` and `AuthenticationChallenge` are not exposed over UniFFI.

---

## 2. `examples/fava-repl` `AuthPrompt` (`examples/fava-repl/modules/auth_prompt/`)

### `AuthPrompt::policy(&self) -> PreparedAuthPolicy`

- Uses `PreparedAuthPolicy::new(move |ctx| BoundAuthPrompt { prompt: prompt.clone(), session: ctx.session() })`.
- Each `Fava` instance built with `$auth.policy()` gets its own `BoundAuthPrompt` carrying that instance's `Live<Option<Session>>`.

### Challenge Resolution & REPL Commands

| Command / Field | Behavior |
|---|---|
| `$auth.pending[i].has_signer` | `true` iff `challenge.account == Some(pk)` and that `Fava` instance's current `session.snapshot()` is `Some(Session::Signer(s))` with `s.public_key() == pk`. |
| `$auth.approve(id)` | Resolves matching logged-in signer live from `PendingEntry.session`. If present, removes pending entry, records `"approved"` in history, and answers `Some(Authenticate { signer })`. If absent (logged out, read-only, anonymous, or challenge account != logged-in key), returns `Err("auth challenge #{id} has no signer; use approve_as({id}, signer)")` without removing the entry. |
| `$auth.approve_as(id, signer)` | Unchanged: removes pending entry, records `"approved"` under `signer.public_key()`, and answers `Some(Authenticate { signer })`. |
| `$auth.decline(id)` / `$auth.pass(id)` | Unchanged. |
| `AuthPromptCard` row actions | Shows `signer ready` + `a approve` when `entry.has_signer` is `true`, and `needs signer` (no `a` action) when `false`. |

### Showcase & PTY Test Alignment

- `examples/fava-repl/showcase/nip42-auth/nip42-auth.fava`: runs unchanged (sections 1, 2, 3, 5, 6 use logged-in Alice; section 4 already uses `$auth.approve_as($id_bob, $bob_signer)`; section 7 uses `$auth.approve_as($id_anon, $alice_signer)`).
- `examples/fava-repl/tests/nip42-auth-terminal.py` (`exercise_interactive_cards`):
  - Challenge #1 (Alice logged in): still approved via `AuthPromptCard` keyboard `a` (`signer ready`).
  - Challenge #2 (mixed Alice + Bob): still passed via `AuthPromptCard` keyboard `p` (`needs signer`).
  - Challenge #3 (Bob's non-logged-in `.with_session($bob_signer)` publish): now shows `needs signer` and is approved via `$auth.approve_as(3, $bob_signer)`.
