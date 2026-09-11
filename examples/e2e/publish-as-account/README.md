# Publishing with an account

This runnable proof creates fresh Alice, Bob, and foreign keys on every run. It uses only public Fava APIs and two owned loopback WebSocket relays.

It proves that:

- an authorless `EventBuilder` published through `fava.to(...).publish(...)` uses the current account;
- `fava.with_account(bob)` selects Bob for one call without changing the current Alice account;
- changing the current account after publication acceptance does not change that publication's author;
- publishing without a current account is refused without adding a Publication;
- an unsigned publication naming an account with no attached signer returns `PublishError::NoSigner` without changing Publications or Events;
- an account with an attached temporarily unavailable signer is distinct: its Publication is accepted and waits for the signer (no `event()`, no `error()`) with zero deliveries, no Route, and no Events or relay work;
- `sign` returns a real signed `Event` without changing Events or Publications and without relay delivery;
- publishing that signed `Event` preserves its author and id;
- a real signed event whose author is absent from Accounts is accepted, delivered without NIP-42, and read back from the relay with a REQ on that relay;
- explicit destinations create no Route;
- NIP-42 challenges for Alice-, Bob-, and foreign-authored sends name the event author as `required_account`; an always-decline policy refuses each delivery (`DeliveryState::Refused`, the relay's `auth-required:` answer) without sending `AUTH`.

The proof waits on retained change observations and on each relay REQ's `EOSE`. It has no polling, mock transport, direct store mutation, raw relay send, or app-side relay driver.

## Shared-suite run

Use the retained shared launcher at `examples/crates/e2e-support/live/run-supervised.py` with profile `ordinary-auth-decline`. It injects `FAVA_E2E_RELAY_URL` and `FAVA_E2E_AUTH_RELAY_URL`; the app rejects non-loopback values and rejects one URL reused for both roles.

The ordinary relay must accept four signed `EVENT` frames, return four successful `OK` frames, then serve those exact ids and signatures through `REQ`/`EVENT`/`EOSE`. Each send to the NIP-42 relay gets its own connection. The relay's challenge on that connection goes to the policy for the send's author; the policy declines, so the relay's `auth-required:` answer refuses the send and no second connection is opened for that author. The NIP-42 relay therefore sees three challenged connections and the policy three challenges. Proving that no `AUTH` frame reaches the wire, and that exactly three challenged connections opened and closed, is the shared fixture's obligation; the app proves the three policy declines and refused deliveries.

The retained Cargo package and integration test are `fava2-publish-as-account` and `tests/e2e.rs`. The retained Bazel targets are `//examples/e2e/publish-as-account:publish-as-account` and `//examples/e2e/publish-as-account:e2e`. The Bazel wrapper is `tests/bazel_e2e.rs`; its declared runfile data includes `//:nostr-rs-relay`, `//examples/crates/e2e-support:nip01-wire`, and the shared fixture files.

With the root-provisioned ordinary relay executable exported, run the Cargo integration test with:

```sh
bazel build //examples/crates/e2e-support:nip01-wire
: "${FAVA_E2E_ORDINARY_RELAY_BIN:?root fixture executable is required}"
FAVA_E2E_NIP01_WIRE_BIN="$PWD/bazel-bin/examples/crates/e2e-support/nip01-wire" \
  cargo test -p fava2-publish-as-account --test e2e -- --nocapture
```

Run the Bazel wrapper with:

```sh
bazel test //examples/e2e/publish-as-account:e2e --test_output=streamed
```

Both wrappers select `ordinary-auth-decline` and invoke only the retained shared launcher.

A successful run prints nine scenario records and `result=passed` with `ordinary_relay_acceptances=4` and `authenticated_relay_challenges=3`.

## Public surface exercised

The app uses `Fava::with_transport_and_authentication`, `Fava::log_in`, `Fava::switch_account`, `Fava::clear_current_account`, `Fava::current_account`, `Fava::account_state`, `Fava::with_account`, `Fava::to`, `ActingAs::sign`, `WriteAt::publish`, `Fava::relays`, `RelayPool::relay`, `Relay::req` and its `ReqItem` stream, `Publication::{current,subscribe_changes}`, `PublicationState` inspection, `fava_relay::AuthenticationPolicy`, `WebSocketTransport`, `LocalSigner`, and ordinary Nostr `EventBuilder`/`Event` verification.

## Deliberate deferral

This app does not claim or attempt a Bob-authored send authenticated as Alice. Cross-author authenticated sends remain explicitly deferred because they would split event authorship from send demand and NIP-42 account binding.
