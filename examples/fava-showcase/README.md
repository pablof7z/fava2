# fava-showcase

The iOS app that shows the Swift bindings working against real relays: Home (the seed account's
follows' notes), Profile (tap a note), Account (create a key, compose, relaunch logged in) and
Relays (the REQs Rust says are open). Design and assumptions:
[Swift bindings](../../docs/specs/swift-bindings.md) (A10, A15, A25 to A31).

- `crates/fava-showcase-native`: the fava crates the app uses, each with `uniffi` on.
- `ios/`: SwiftUI sources, `project.yml` (XcodeGen; the `.xcodeproj` is generated), and
  `UITests/`: the behavior tests and the scroll test, against real relays.
- `measure/signposts.py`: reads the scroll test's signposts.

## Tools

macOS with Xcode (iOS 26 simulator, an "iPhone 17 Pro"), Rust through `tools/bazelw` (Bazel is
fetched by the wrapper), [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`)
and either [XcodeBuildMCP](https://github.com/cameroncooke/XcodeBuildMCP) (`xcodebuildmcp`) or plain
`xcodebuild`.

## Commands

From the repository root:

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-showcase/crates/fava-showcase-native" --out "$PWD/examples/fava-showcase/ios/build"
cd examples/fava-showcase/ios && xcodegen generate
xcodebuildmcp simulator build-and-run --project-path "$PWD/Showcase.xcodeproj" --scheme Showcase --simulator-name "iPhone 17 Pro"
xcodebuildmcp simulator test --project-path "$PWD/Showcase.xcodeproj" --scheme Showcase --simulator-name "iPhone 17 Pro"
```

Without XcodeBuildMCP: `xcodebuild test -project Showcase.xcodeproj -scheme Showcase -destination 'platform=iOS Simulator,name=iPhone 17 Pro'`.
One test: `--extra-args=-only-testing:ShowcaseUITests/ShowcaseUITests/testLeavingAProfileClosesItsRequests`.

The UI tests need network access to purplepag.es, relay.primal.net, relay.damus.io and nos.lol, and
publish one real note per run from a freshly generated key. The app's files live in
`$SHOWCASE_DATA_DIRECTORY` when it is set (the tests set it, so each starts clean).

## The scroll test and its numbers

`ScrollUITests` pages Home to 3,000 rows, swipes fast up and down 50 times, from an empty cache and
again after a relaunch, with flings between two points of the window (swiping the list element
resolves thousands of rows and is too slow to reach 3,000). It takes about 40 minutes on the
simulator (two runs of about 10 to 12 minutes of paging, then the swipes). Capture the signposts while it runs, in Release
(Swift debug builds are slower than what ships):

```sh
xcrun simctl spawn booted log stream --signpost --style ndjson --predicate 'subsystem BEGINSWITH "fava2"' > signposts.ndjson
xcodebuildmcp simulator test --project-path "$PWD/Showcase.xcodeproj" --scheme Showcase --simulator-name "iPhone 17 Pro" --configuration Release --extra-args=-only-testing:ShowcaseUITests/ScrollUITests
python3 -I examples/fava-showcase/measure/signposts.py signposts.ndjson
```

Simulator numbers run on the Mac's CPU. They are not the iPhone gate of the spec.
