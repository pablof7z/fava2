# Quickstart & Validation Guide: Remove NIP-42 Signer Prop-Drilling and Bound Signer Retention

**Branch**: `021-remove-signer-propdrilling` | **Date**: 2026-12-06 | **Plan**: [plan.md](plan.md)

## Prerequisites

- Run all commands from the repository root (on branch `021-remove-signer-propdrilling`).
- Bazel wrapper (`tools/bazelw`) and Python 3 available on `PATH` (for `nip42_auth_terminal`).

## 1. Automated Verification Commands (Bazel)

### Core Library Unit, Integration, Doc, and BDD Suites

```bash
tools/bazelw test \
  //crates/fava-relay:tests \
  //crates/fava-relay:integration \
  //crates/fava-relay:bdd \
  //crates/fava-relay:doc \
  //crates/fava-publications:tests \
  //crates/fava-publications:bdd \
  //crates/fava-publications:doc \
  //crates/fava-subscriptions:tests \
  //crates/fava-subscriptions:bdd \
  //crates/fava-subscriptions:doc \
  //crates/fava-relay-pools:tests \
  //crates/fava-relay-pools:bdd \
  //crates/fava-relay-pools:doc \
  //crates/fava-transport-websocket:tests \
  //crates/fava-transport-websocket:bdd \
  //crates/fava-transport-websocket:doc \
  //crates/fava:tests \
  //crates/fava:scoped-sdk \
  //crates/fava:bdd \
  //crates/fava:doc
```

### REPL Unit Tests, Headless NIP-42 Showcase, and Real-PTY Terminal Test

```bash
tools/bazelw test \
  //examples/fava-repl:tests \
  //examples/fava-repl:auth_prompt_scripts \
  //examples/fava-repl:nip42_auth_terminal
```

### Clean-Break Audit (Zero Leftover Prop-Drilling Symbols)

```bash
rg -n "AuthIdentity|bound_signers|with_auth|challenge\.signer" crates/ examples/
```

Expected outcome: zero matches (exit code `1`).

## 2. End-to-End Validation Scenarios

Each scenario maps directly to the acceptance criteria in [spec.md](spec.md) and the contracts in [contracts/](contracts/):

1. **Immediate Ephemeral Signer Release in `fava-publications` (TTS29 reproduction)**
   - **Covered by**: `//crates/fava-publications:tests` and `//crates/fava:tests`.
   - **Flow**: Create `ephemeral = Arc::new(LocalSigner::generate())` and `weak = Arc::downgrade(&ephemeral)`. Publish a draft with `.with_session(ephemeral)` to a stepped relay that has not yet answered `OK`, drop caller's `Arc`, wait for `record.event.sig.is_some()`, assert `weak.strong_count() == 0` *before* relay `OK` arrives, then reply `OK true` and verify `RelayAnswer::Accepted`.
   - **Additional checks**: Verify `weak.strong_count() == 0` immediately on pre-signed publish, on `stop(id)` (both with and without `start_delivery()`), on `SignError::Signer`, and after concurrent `bind_signer` during slow async signing.

2. **Zero Ephemeral Signer Retention in `fava-subscriptions` and `LiveQuery`**
   - **Covered by**: `//crates/fava-subscriptions:tests` and `//crates/fava:tests`.
   - **Flow**: Pass `ephemeral` via `Scope::default().with_session(ephemeral)` to `FavaSubscriptions::subscribe` (and via `LiveQuery::with_session(ephemeral)`), drop caller's `Arc`, and assert `weak.strong_count() == 0` while the subscription / live query remains open and forwards `challenge.account == Some(ephemeral.public_key())` on NIP-42 `AUTH`.

3. **Account-Only NIP-42 `AUTH` Execution Across Relays, Pools, and `Fava`**
   - **Covered by**: `//crates/fava-relay:integration`, `//crates/fava-relay:bdd`, `//crates/fava-relay-pools:tests`, `//crates/fava-transport-websocket:tests`, and `//crates/fava:bdd`.
   - **Flow**: Verify proactive `AUTH`, `CLOSED auth-required:` and `OK false auth-required:` parking/retry, `AcceptUserRelays` silent auto-auth via `AuthContext::session()`, fall-through on non-logged-in `.with_session(bob_signer)` overrides, multi-account pool socket splitting, republishing another author's pre-signed event under the logged-in session, and restored pre-signed publication authentication without `bind_signer`.

4. **Interactive REPL `AuthPrompt` via `PreparedAuthPolicy` + `AuthContext::session()`**
   - **Covered by**: `//examples/fava-repl:tests`, `//examples/fava-repl:auth_prompt_scripts` (`examples/fava-repl/showcase/nip42-auth/nip42-auth.fava`), and `//examples/fava-repl:nip42_auth_terminal`.
   - **Flow**: Confirm logged-in Alice challenges show `signer ready` and approve via keyboard `a` / `$auth.approve(id)`, mixed-identity challenges show `needs signer` and pass via `p`, and non-logged-in Bob `.with_session($bob_signer)` challenges show `needs signer` and approve via `$auth.approve_as(id, $bob_signer)`.
