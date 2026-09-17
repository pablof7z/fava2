# relay authentication

this app runs seven asserted NIP-42 scenarios through `Fava::with_transport_and_authentication` and the production `WebSocketTransport`. it generates disposable Alice, Bob, late-signer, and foreign keys on every run and accepts only harness-owned loopback `ws://` endpoints.

```console
bazel test //examples/e2e/relay-auth:e2e --test_output=all
```

the Cargo integration test also uses the same shared lifecycle and requires a prepared verifier rather than building or downloading one inside the test:

```console
bazel build //examples/crates/e2e-support:nip01-wire
FAVA_E2E_NIP01_WIRE_BIN="$PWD/bazel-bin/examples/crates/e2e-support/nip01-wire" \
  examples/e2e/relay-auth/cargo-e2e.sh
```

the all-Cargo prerequisite is `cargo build -p e2e-support --locked --bin nip01_wire`, followed by `FAVA_E2E_NIP01_WIRE_BIN="$PWD/target/debug/nip01_wire" examples/e2e/relay-auth/cargo-e2e.sh`. absent or non-executable input fails; no scenario is skipped. both entrypoints select the shared `auth-matrix` profile in `examples/crates/e2e-support/live/run-supervised.py`; there is no app-private launcher. the profile must inject:

- `FAVA_E2E_AUTH_ACCEPT_URL`: verify kind-22242 ids, signatures, exact challenge tags, and relay tags; reject unauthenticated `REQ`/`EVENT` with `auth-required:`; accept valid `AUTH`; resume the exact request on the same socket. its audit must observe separate concurrent connections: Bob's EVENT is resent byte-for-byte after Bob's AUTH while the original Bob-filtered REQ remains blocked, then Alice's AUTH resumes that exact subscription id and filter and returns Bob's event plus EOSE. a later-author EVENT must remain blocked until its signer attachment produces AUTH. the released REQ connection must close without AUTH.
- `FAVA_E2E_AUTH_DECLINE_URL`: challenge and reject the foreign EVENT with `auth-required:`, retain a wire audit through client closure, and fail the profile if any AUTH arrives. the runner must accept the audit only after observing exactly one opened and closed connection with no AUTH marker.
- `FAVA_E2E_AUTH_REJECT_URL`: enforce authentication, then answer a valid `AUTH` with `OK false "error: ..."`.
- `FAVA_E2E_AUTH_RESTRICTED_URL`: enforce authentication, then answer a valid `AUTH` with `OK false "restricted: ..."`; fail if another `AUTH` follows.
- `FAVA_E2E_AUTH_STALE_URL`: on attempt 1, challenge and reject the `REQ`, then close while its policy future is pending. on attempt 2, challenge and reject the replacement `REQ`; after its first valid `AUTH`, send a replacement challenge; after the second valid `AUTH`, send `OK true` for the superseded AUTH id, require that no `REQ` resumes, and then send a third challenge as the positive ordered witness. after the third valid `AUTH`, acknowledge only that current id, require the client to resend the exact subscription id and filter, and only then return `EOSE`. all challenges and AUTH ids must be distinct, and the fixture must fail on any AUTH written by attempt 1 or any unsolicited EOSE path.

all endpoints must be disposable loopback listeners with bounded readiness and shutdown. fixture inspection is wire-side only; the app receives no fixture control API.

the scenarios prove that an unbound read decision can remain pending while Bob's separate author-bound publication authenticates and succeeds; the read, made through a scoped explicit relay subscription, can then authenticate as Alice and observes exactly Bob's event followed by `EOSE`, so the relay itself sent it. another send, from `Relay::send`, stays unsettled for 500 ms after the policy decides while its signer capability is observed unavailable, then is accepted once Accounts attaches the signer; without that wait the relay's `auth-required:` answer would have refused it at once. a foreign signed author absent from Accounts reaches policy with that exact `required_account`, is declined, emits no AUTH under the fixture's wire-enforced audit, and its delivery is `Refused` with the relay's `auth-required:` answer. relay rejection and `restricted:` refuse the send with the relay's own AUTH answer (`error: ...`, `restricted: ...`), with no policy retry. releasing a read that holds the relay's last handle cancels its policy future. a reconnect rejects the old policy result; after a stale AUTH acknowledgement, a further challenge positively witnesses that no REQ resumed, and only the final valid acknowledgement may cause the exact REQ followed by `EOSE`.

public surface exercised: `Fava::{with_transport_and_authentication,scoped,subscribe,relays,add_account,add_signer,can_sign_as,account_state,shutdown}`, `FavaHandle::{publish,subscribe}`, `Scope`, `Sources`, `Subscription::next`, `RelayPool::relay`, `Relay::send`, `Sent`, `fava_relay::{AuthenticationPolicy,AuthenticationChallenge,AuthenticationDecision}`, `WebSocketTransport`, `Accounts`, `LocalSigner`, publication signing and delivery observation, and ordinary Nostr builders, filters, signatures, and ids. the app has no retry loop, global authentication state, transport/store bypass, mock, polling, or persistent key material.

package: `fava2-relay-auth`. Cargo integration test: `tests/e2e.rs`. binary target: `//examples/e2e/relay-auth:relay-auth`. automated target: `//examples/e2e/relay-auth:e2e`; root Cargo and Bazel aggregates include both app and verifier prerequisites. `examples/e2e/relay-auth/RUN-CARGO-WEAKER.log` remains historical weaker-proof evidence. the current strict Cargo run is retained in `examples/e2e/relay-auth/RUN-CARGO.log`; uncached Bazel output is retained at `bazel-testlogs/examples/e2e/relay-auth/e2e/test.log`. both predate the `fava-relay` API: they required the old initial-response record and relay occurrence, which the app now replaces with the relay's own REQ items.
