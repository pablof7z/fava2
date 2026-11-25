# Swift bindings and native apps

## Ownership

- `fava-cli` selects and packages the native archive slices and generates the Swift package. `fava-uniffi` and `fava-uniffi-macros` project Rust values and live updates. [Packager](../../../crates/fava-cli/src/swift.rs) · [Binding helpers](../../../crates/fava-uniffi/src/lib.rs) · [Macros](../../../crates/fava-uniffi-macros/src/lib.rs)
- `fava-groups-native` and `fava-showcase-native` declare feature-specific native imports. The respective Swift apps own rendering, navigation and local settings. [Groups bridge](../../../examples/fava-groups/crates/fava-groups-native/src/lib.rs) · [Showcase bridge](../../../examples/fava-showcase/crates/fava-showcase-native/src/lib.rs)
- The independent Swift relay experiment drives shared request scenarios. [Rust fixture and barrier](../../../crates/fava-relay/tests/bdd.rs#L69-L147) · [Production writes](../../../crates/fava-relay/src/relay.rs#L1194-L1303)

## Design issues

- [The packager can lose a declaring crate's Swift configuration](../findings/platform/packager-guesses-projection-owner.md)
- [The first native library decides the Swift interface for all targets](../findings/platform/first-library-decides-all-swift-slices.md)
- [The profile screen opens the same author twice](../findings/platform/profile-screen-opens-the-same-author-twice.md)
- [The corrupt key test writes outside the path the app reads](../findings/platform/corrupt-key-test-writes-a-different-path.md)
- [A scroll measurement can report negative elapsed time](../findings/platform/scroll-clock-drops-the-date.md)
- [The warm scroll test depends on another test's process memory](../findings/platform/warm-scroll-depends-on-test-process-state.md)
- [The Swift experiment can close a request before sending it](../findings/platform/native-relay-close-overtakes-request.md)
- [The Swift scenario runner accepts tables it never checks](../findings/platform/native-relay-runner-ignores-extra-step-tables.md)
