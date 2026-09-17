# reactive feed

this app builds its feed as one chain of live values through ordinary `Fava` assembly. the current account as a live set, `fava.accounts().live().map(|a| a.current().into_iter().collect())`, feeds `fava_follows::follows`, whose followed keys feed `fava_simple_groups::saved_by`, whose groups feed `fava_simple_groups::state_of`. the app reads only the resulting `Live<Vec<SimpleGroupState>>` (and keeps the followed-keys value to check it). no app code reacts to an account switch or a list change; there is no mirrored `Value`, polling of app state, direct store/transport access, mock, or persistent key.

its asserted scenario selects viewer A, adds Bob to A's follows, replaces Alice's saved groups, removes Alice while preserving Bob's shared contribution, switches to viewer B, then clears the selection. every step rereads the same value after its change and checks the complete group level plus which of the three relays this `Fava` holds a connection to. a relay stays connected only while something made from it is held, so connections open and close with the chain's demand, including the retraction to no relays once no account is selected. at each level with an account selected, the app asks only the relevant relay through `fava.scoped(Scope { sources: Sources { on_relays: ... } }).subscribe(...)`: the discovery relay sends the selected account's follow list and the followed authors' saved lists that produce the shown groups, and each group's relay sends the metadata shown for it, signed by the key its NIP-11 document names.

a separate ordinary `Fava` publisher seeds through public fixed-destination publication, so the feed's assembly starts with an empty event store. edits made after the feed opens carry the time they are made: a relay asks for a grown list of authors with `since` set to when it merged its REQs, so an edit stamped earlier would not be sent. all people and viewer keys are freshly generated; group authority keys and three relays are disposable fixture-owned values.

run:

```console
examples/e2e/reactive-feed/run.sh
```

package: `fava2-reactive-feed`. binary target: `//examples/e2e/reactive-feed:reactive-feed`; automated target: `//examples/e2e/reactive-feed:e2e`; Cargo test: `cargo test -p fava2-reactive-feed --test e2e`. both tests select the shared `reactive-feed` profile and invoke only `run-supervised.py`. the Bazel test declares `//:nostr-rs-relay` and `//examples/crates/e2e-support:nip01-wire`, receives their exact `$(rootpath ...)` values, and passes them as `FAVA_E2E_ORDINARY_RELAY_BIN` and `FAVA_E2E_NIP01_WIRE_BIN`.

e2e-fixture-wiring must add the shared `reactive-feed` profile while preserving bounded post-bind readiness, process-group ownership, and loopback-only URLs. it must inject `FAVA_E2E_RELAY_URL` as the discovery relay and `FAVA_E2E_INDEXER_URL`/`FAVA_E2E_FALLBACK_URL` as group relays. each group relay's NIP-11 document must expose a distinct fresh `self` public key, with its matching disposable signing secret injected as `FAVA_E2E_INDEXER_SECRET_KEY` or `FAVA_E2E_FALLBACK_SECRET_KEY`. both group relays must accept and replay kinds `39000`–`39005`; all three must accept and replay replaceable kinds `3` and `10009` with EOSE. the shared fixture target must carry every profile executable in Cargo and Bazel runfiles.
