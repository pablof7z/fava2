# simple groups

this executable creates two disposable groups on two owned NIP-29 relays, observes relay-authored state through `fava_simple_groups::state_of` (a `Live<Vec<SimpleGroupState>>`), changes metadata and membership with real management events, publishes one signed event to both groups through two composed `apply` calls, and reads that event through both `events_in` subscriptions. it also keeps one `saved_by` live value while a newer accepted kind `10009` winner replaces the prior saved-group list. each state event is checked against its host: it is signed by the key in the host's NIP-11 document (`fava.relays().relay(url).nip11()`), and a scoped explicit-relay subscription shows that the host relay sends it and the other group relay does not.

its Fava assembly installs an app-local `fava_relay::AuthenticationPolicy` only for the two fixture group URLs. challenges with no required account or the selected disposable account authenticate as that account through Accounts; every other relay or required author is declined. this uses `Fava::with_transport_and_authentication` and does not alter `Fava::new`, shared policy state, or production defaults.

its qualification scenario publishes host-signed and foreign-signed kind `39000` events through Fava to a third owned relay. the relay initially serves a real NIP-11 document without `self`, and a `relay.req` shows the relay sends both events while the group's state stays empty. after the fixture enables `self`, the app drops the fixed-group `state_of` operation, which releases the relay's connection, then starts a new `state_of` operation from another fixed snapshot. a relay's document is fetched again when the relay connects anew, and the replacement operation admits only the event whose author equals the newly fetched `self`. the app does not inject events or document state.

run `./examples/e2e/simple-groups/run.sh`. it selects the shared launcher's `simple-groups` profile. that profile must supply these values to the app process; they are not pre-existing host services:

```text
FAVA_E2E_NIP29_RELAY_A_URL=ws://127.0.0.1:PORT
FAVA_E2E_NIP29_RELAY_B_URL=ws://127.0.0.1:PORT
FAVA_E2E_NIP11_RELAY_URL=ws://127.0.0.1:PORT
FAVA_E2E_NIP11_HOST_NSEC=nsec...
FAVA_E2E_NIP11_CONTROL_SOCKET=/path/to/owned-fixture.sock
```

relay A and relay B must be fresh, independently addressed, actual NIP-29 implementations. each must expose its real relay signing key as NIP-11 `self`, allow a disposable creator to create a unique group, turn kind `9002` into relay-authored kind `39000` state, turn kind `9000` into relay-authored membership state, accept ordinary kind `10009`, and accept one text note containing valid `h` tags for groups hosted by both relays. rejection of that multi-`h` event is reported as a real upstream incompatibility, not treated as success.

the third relay must be a fresh permissive local relay that accepts both supplied signed kind `39000` events. its actual NIP-11 response starts without `self`. its unix control socket accepts `enable-self\n`, atomically changes the HTTP-served document to `self = <public key derived from FAVA_E2E_NIP11_HOST_NSEC>`, then replies `self-enabled\n`. the socket is fixture lifecycle control only: all event writes, reads, and document reads still use public Fava relay APIs. it must notify rather than require polling.

`tests/e2e.rs` runs the Cargo-built app through the same shared launcher and requires explicit executable paths in `FAVA_E2E_ORDINARY_RELAY_BIN`, `FAVA_E2E_GROUP_RELAY_BIN`, and `FAVA_E2E_NIP01_WIRE_BIN`: `cargo test -p fava2-simple-groups --locked --test e2e -- --nocapture`. `//examples/e2e/simple-groups:e2e` is the matching Rust runfiles wrapper; it resolves all three declared tools plus the app and launcher from Bazel runfiles and gives the launcher only Bazel's writable temporary directory. it uses no `rules_shell` target or private launcher. `cargo test --no-run` and the Bazel binary target prove compilation only. a passing Cargo E2E or `:e2e` run proves the real AUTH, management, two-relay multi-`h`, reactive winner, foreign-author, and reconnect-refreshed key scenarios.

the shared `simple-groups` profile now supplies two independently keyed patched Verse relays and the mutable-self qualification relay. functional runs may explicitly provide the recorded prepared Verse executable as `FAVA_E2E_GROUP_RELAY_BIN`; declaring and reproducing that pinned executable in root Cargo/Bazel remains core-owned. compilation alone does not prove management effects, multi-`h` acceptance, saved-group replacement, or document-key requalification; only a successful full profile run does.
