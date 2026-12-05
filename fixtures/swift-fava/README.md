# swift-fava

The app-flow tests of the Swift bindings: `fava-cli swift` builds `swift-fava-native`, a native
crate that lists the crates an app uses, into a Swift package, and a macOS `swift test` does what an
app does. Every test reads through the one door Swift has, live values and feeds observed on the
main actor, and no test line polls or sleeps (`until` in `Support.swift` waits for what it read to
change).

- `AppFlowTests` (against a local relay): constructs a `Fava` with a SQLite cache on disk, the
  WebSocket transport and the outbox router, logs in with a generated local key, shows a feed of
  its own notes, publishes a note, and waits to be pushed that note into the feed and the relay's
  `OK` into the publication's state; a second `Fava` with a cache of its own is then sent the note
  by the relay.
- `BlossomTests` (local loopback HTTP server, no external dependencies): `ServerList` editing and
  reactive `blossomServers(for:)` observation, `Data` and file uploads with progress and BUD-02
  kind `24242` auth, streaming and collected downloads with 401 auth retry, automatic fallback on
  404 / corrupt SHA-256 / mid-stream TCP drop (`.reset`) / author kind `10063`, `blossomList` with
  `since`/`until` and 401 retry, `blossomDelete`, and prompt mid-transfer Swift `Task` cancellation.
- `FeedRowsTests` (no relay): `FeedRows` applies a scripted run of insertions at every position,
  same-id upgrades, a deletion and two refilters, and ends equal to the feed's list, which the
  test reads with `listOfFeed(feed:)`, a function of this crate (`src/lib.rs`) and not product API.
- `HeldLiveTests` (no relay): `@Held` and `@Live` in hosted SwiftUI views run their closure once
  per view and inputs, across parent re-renders and key changes, release the previous value, and
  make a feed again when its input changes. `FeedScreen.swift` is the screen an app writes; its
  test renders the list to pixels and recognizes the text with Vision, to assert the rows and the
  author names that were drawn. That test waits for AppKit's rows by looking (AppKit tells nobody
  when it has built them), the one place a test here does.

The relay is the repository's `fava-local-relay` (`//:local-relay`), started by the E2E launcher on
a free port; the launcher puts its address in `{relay}`, which the test reads as `FAVA_RELAY_URL`.

```sh
tools/bazelw build //:local-relay
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-fava" --out "$PWD/fixtures/swift-fava/build" --target aarch64-apple-darwin
relay_bin="$(tools/bazelw cquery --output=files //:local-relay)"
python3 fixtures/e2e-support/live/run-supervised.py --relay-bin "$PWD/$relay_bin" \
  -- env FAVA_RELAY_URL={relay} swift test --package-path fixtures/swift-fava
```

Run without a relay, `swift test` fails `AppFlowTests`, naming `FAVA_RELAY_URL`.
