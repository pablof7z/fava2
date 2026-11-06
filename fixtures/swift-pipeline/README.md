# swift-pipeline

The test of the Swift pipeline: `fava-cli swift` builds `swift-pipeline-native`, a native crate that
lists the projected crates under test and a source of events, into a Swift package, and a macOS
`swift test` crosses an event, errors, NIP-19 values and a live wake through it.

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-pipeline" --out "$PWD/fixtures/swift-pipeline/build" --target aarch64-apple-darwin
swift test --package-path fixtures/swift-pipeline
```
