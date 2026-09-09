# fava-e2e-relay-fixture

This crate is a Cargo dependency carrier for the pinned
`nostr-rs-relay 0.8.12` source. It has no `[[bin]]` target and therefore does
not produce an ordinary-relay executable through Cargo.

The declared executable is Bazel's `//:nostr-rs-relay`. Bazel applies
[`nostr-rs-relay-post-bind.patch`](../../nostr-rs-relay-post-bind.patch),
builds the relay, and exposes it as a test runfile. A Bazel E2E target must
declare that label as `data` and set `FAVA_E2E_ORDINARY_RELAY_BIN` from its
runfile location. The launcher only receives that path; it never downloads or
builds a relay while a test is running.

For a Cargo-run test that deliberately consumes the Bazel-prepared input,
prepare it first and pass the resulting executable path explicitly:

```sh
tools/bazelw build //:nostr-rs-relay
relay_bin="$(tools/bazelw cquery --output=files //:nostr-rs-relay)"
test -x "$relay_bin"
FAVA_E2E_ORDINARY_RELAY_BIN="$relay_bin" \
  CARGO_HOME="$PWD/tmp/cargo-home" \
  CARGO_TARGET_DIR="$PWD/tmp/e2e-cargo-target" \
  tools/cargow test -p fava2-publish-as-account
```

This is intentionally a mixed Bazel-preparation/Cargo-consumption recipe, not
an all-Cargo relay build. Both Cargo paths are workspace-local; it does not
depend on a user cache.
