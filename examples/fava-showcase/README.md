# fava-showcase

The iOS app that shows the Swift bindings working against real relays: Home (the seeded
account's follows' notes), Profile (tap a note), and Account (create a key, compose, relaunch
logged in). Design and assumptions: [Swift bindings](../../docs/specs/swift-bindings.md)
(A10, A15, A25 to A28).

- `crates/fava-showcase-native`: the fava crates the app uses, each with `uniffi` on.
- `ios/`: SwiftUI sources, `project.yml` (XcodeGen; the `.xcodeproj` is generated), and
  `UITests/`, the behavior test against real relays.

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-showcase/crates/fava-showcase-native" --out "$PWD/examples/fava-showcase/ios/build"
cd examples/fava-showcase/ios && xcodegen generate
xcodebuildmcp simulator build-and-run --project-path "$PWD/Showcase.xcodeproj" --scheme Showcase --simulator-name "iPhone 17 Pro"
xcodebuildmcp simulator test --project-path "$PWD/Showcase.xcodeproj" --scheme Showcase --simulator-name "iPhone 17 Pro"
```

The UI tests need network access to purplepag.es, relay.primal.net, relay.damus.io and nos.lol, and
publish one real note per run from a freshly generated key.
