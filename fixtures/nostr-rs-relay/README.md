# nostr-rs-relay fixture

This standalone Cargo workspace carries the pinned `nostr-rs-relay 0.8.12`
dependency and its lockfile. Keeping it outside the root workspace prevents
the relay's older SQLite dependency from entering the application's Cargo
graph. The package has no `[[bin]]` target and does not produce a relay
executable through Cargo.

The declared executable is Bazel's `//:nostr-rs-relay`. Bazel reads this
workspace through the `nostr_rs_relay_crates` crate repository, applies
[`nostr-rs-relay-post-bind.patch`](../../nostr-rs-relay-post-bind.patch), builds
the relay, and exposes it as a test runfile. A Bazel E2E target must declare
that label as `data` and set `FAVA_E2E_ORDINARY_RELAY_BIN` from its runfile
location. The launcher only receives that path; it never downloads or builds a
relay while a test is running.

Prepare a Cargo-run E2E test from the repository root with the fixture commands
in [`docs/testing.md`](../../docs/testing.md). This is intentionally a mixed
Bazel-preparation/Cargo-consumption flow: Cargo does not build the relay.
