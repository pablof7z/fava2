# swift-fava

The app-flow test of the Swift bindings: `fava-cli swift` builds `swift-fava-native`, a native
crate that lists the crates an app uses, into a Swift package, and a macOS `swift test` does what an
app does against a local relay. It constructs a `Fava` with a SQLite cache on disk, the WebSocket
transport and the outbox router, logs in with a generated local key, subscribes with a filter,
publishes a note, and waits to be pushed that note, the relay's `OK` and the relay's echo of it
on the open REQ. No test line polls or sleeps.

The relay is the repository's pinned `nostr-rs-relay`, started by the E2E launcher on a free port;
the launcher puts its address in `{relay}`, which the test reads as `FAVA_RELAY_URL`.

```sh
tools/bazelw build //:nostr-rs-relay
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-fava" --out "$PWD/fixtures/swift-fava/build" --target aarch64-apple-darwin
python3 examples/crates/e2e-support/live/run-supervised.py --relay-bin "$(tools/bazelw cquery --output=files //:nostr-rs-relay 2>/dev/null)" -- env FAVA_RELAY_URL={relay} swift test --package-path fixtures/swift-fava
```

Run without a relay, `swift test` fails the relay test, naming `FAVA_RELAY_URL`.
