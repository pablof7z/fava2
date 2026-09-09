# reactive feed

this app runs one retained `Query<SimpleGroupState>` through ordinary `Fava` assembly. its selected-account input is `Query::live(accounts.live()).filter_map(...)`; it composes directly into `fava_follows::followed_by`, `fava_simple_groups::saved_by`, and `fava_simple_groups::state_of`. there is one app `Subscription`, no mirrored `Value`, child-query subscription, polling, direct store/transport access, mock, or persistent key.

its asserted scenario selects viewer A, adds Bob to A's follows, replaces Alice's saved groups, removes Alice while preserving Bob's shared contribution, switches to viewer B, then clears selection. every step rereads the same handle after its edge signal and checks the complete group level plus exact live relay-demand counts, including additions and retractions. a separate ordinary `Fava` publisher seeds through public fixed-destination publication, so the retained query assembly starts with an empty event store. every active relay source must then report successful processed EOSE with at least one received event, and result associations must carry discovery and group-relay occurrences. all people and viewer keys are freshly generated; group authority keys and three relays are disposable fixture-owned values.

run:

```console
examples/e2e/reactive-feed/run.sh
```

package: `fava2-reactive-feed`. binary target: `//examples/e2e/reactive-feed:reactive-feed`; automated target: `//examples/e2e/reactive-feed:e2e`; Cargo test: `cargo test -p fava2-reactive-feed --test e2e`. both tests select the shared `reactive-feed` profile and invoke only `run-supervised.py`. the Bazel test declares `//:nostr-rs-relay` and `//examples/crates/e2e-support:nip01-wire`, receives their exact `$(rootpath ...)` values, and passes them as `FAVA_E2E_ORDINARY_RELAY_BIN` and `FAVA_E2E_NIP01_WIRE_BIN`.

e2e-fixture-wiring must add the shared `reactive-feed` profile while preserving bounded post-bind readiness, process-group ownership, and loopback-only URLs. it must inject `FAVA_E2E_RELAY_URL` as the discovery relay and `FAVA_E2E_INDEXER_URL`/`FAVA_E2E_FALLBACK_URL` as group relays. each group relay's NIP-11 document must expose a distinct fresh `self` public key, with its matching disposable signing secret injected as `FAVA_E2E_INDEXER_SECRET_KEY` or `FAVA_E2E_FALLBACK_SECRET_KEY`. both group relays must accept and replay kinds `39000`–`39005`; all three must accept and replay replaceable kinds `3` and `10009` with EOSE. the shared fixture target must carry every profile executable in Cargo and Bazel runfiles.

current public APIs cover the requested graph and retained demand reconciliation; no Fava library gap was found. the shared `reactive-feed` profile now supplies the required NIP-11 `self` identities and disposable keys. the Cargo and Bazel E2E targets both pass the complete six-level scenario against that profile.
