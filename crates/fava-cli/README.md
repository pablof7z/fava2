# fava-cli

The fava command. Today it has one subcommand: `fava-cli swift` packages an app's native crate as
a Swift package, the way [Swift bindings](../../docs/specs/swift-bindings.md) describes.

```sh
tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-pipeline" --out "$PWD/fixtures/swift-pipeline/build" --target aarch64-apple-darwin
```

Run this repository command from its root; file arguments are absolute because Bazel runs the
command from its runfiles directory. A built `fava-cli` takes the same arguments directly.

The native crate is a Cargo package whose `[lib]` is a `staticlib` and whose dependencies are the
fava2 crates the app uses, each with its `uniffi` feature on. That manifest is the app's whole
feature declaration; the command reads no other file.

```toml
[lib]
crate-type = ["staticlib"]

[dependencies]
fava-nip19 = { workspace = true, features = ["uniffi"] }
fava-primitives = { workspace = true, features = ["uniffi"] }
```

The command:

1. builds the crate with Cargo in release for each `--target` (default `aarch64-apple-ios` and
   `aarch64-apple-ios-sim`), with `panic = "abort"` so a Rust bug stops the app instead of
   silently ending a task, and with the deployment targets the package declares;
2. generates the Swift API of every projected crate in the library with `uniffi_bindgen`, one Swift
   file and one C module per crate;
3. writes `<out>/FavaFFI.xcframework` (the libraries and headers), `<out>/Sources/FavaGenerated/`
   (the generated files), `<out>/Sources/Fava/` (the `swift/*.swift` files of each crate whose
   UniFFI module the built library has, which is read from the library and not from Cargo's
   feature resolution) and `<out>/Package.swift`, a package named `Fava`. `FavaGenerated`
   compiles in Swift 5 language mode, because UniFFI's async callback code does not compile in
   Swift 6; `Fava` compiles in Swift 6 mode on top of it and re-exports it, so an app writes
   `import Fava`. A crate's own `swift/` files `import FavaGenerated`.

The command needs a full Xcode (`xcodebuild -create-xcframework`, the iOS SDKs). It builds and
packages with the developer directory of the first of `DEVELOPER_DIR` and `xcode-select --print-path`
that holds `usr/bin/xcodebuild`, so a `DEVELOPER_DIR` that names the Command Line Tools (which
`tools/bazelw` sets for Bazel's own C toolchain) does not stop it, and nobody sets a variable to run it.
Cargo and `xcodebuild` run with `CC`, `CXX` and `SDKROOT` removed, so a build script that compiles C
(SQLite's) uses that Xcode's clang and SDK and not the Command Line Tools' clang that `tools/bazelw`
exports for Bazel.

`<out>` is replaced on every run and is build output: do not commit it. Nothing else is
configurable: another tool, a second module layout or another output shape is another
subcommand's job.
