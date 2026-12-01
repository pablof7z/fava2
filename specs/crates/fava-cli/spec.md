# Feature Specification: `fava-cli`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-cli`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/swift-bindings.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-cli` is the first-class Rust command that packages a consumer app's native Rust crate as a single Swift package (`Fava`). Today it exposes one subcommand: `fava-cli swift <native_crate> --out <dir> [--target <triple>...]`.

- **Owns**:
  - CLI parsing and input validation for `fava-cli swift` (native crate directory or `Cargo.toml` path, `--out`, repeatable `--target` defaulting to `aarch64-apple-ios` and `aarch64-apple-ios-sim`).
  - Consumer Cargo manifest validation (existence, package manifest rather than virtual workspace, `[lib]` `staticlib` target).
  - Running Cargo release builds per target with `CARGO_PROFILE_RELEASE_PANIC=abort` and Apple deployment target environment variables, using a resolved full Xcode `DEVELOPER_DIR` with `CC`, `CXX`, and `SDKROOT` cleared.
  - Generating UniFFI Swift bindings and C headers from the built static library via `uniffi_bindgen` with `[crate-roots]` so per-crate `uniffi.toml` options (`omit_argument_labels`, `package_functions`) apply.
  - Emitting one unified Swift package (`Fava`) consisting of `Package.swift`, `FavaFFI.xcframework` (assembled by `xcodebuild -create-xcframework` with a generated `module.modulemap`), `Sources/FavaGenerated/`, `Sources/Fava/Exports.swift`, and top-level `swift/*.swift` files from only the crates whose UniFFI module is present in the built library.
- **Does NOT own**:
  - Per-crate UniFFI projections, the shared Tokio runtime, live-value macros, or SwiftUI wrappers (`fava-uniffi`, `fava-uniffi-macros`, `fava`, `fava-feed`, `fava-profile`, `fava-follows`, `fava-blossom`, `fava-simple-groups`, etc. own their own `uniffi` feature and `swift/` files).
  - Separate custom feature catalogs (`.nmp.toml`), Python wrapper scripts, manual C ABI glue, Xcode `.xcodeproj` generation, or Android/Kotlin packaging.
  - Repository-internal Bazel build orchestration (`tools/bazelw` owns building/testing this repository and invoking `fava-cli`; `fava-cli swift` keeps consumer Cargo compilation).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-29 06:50–07:42 | `digdig` `7800/transcript^8`, `^10`, `^19` | `nmp` | UniFFI is the universal binding layer; no hand-written C ABI or hybrid lanes. |
| 2026-08-11 10:51–11:45 | `digdig` `17541/transcript^170`, `^372`, `^491` | `nmp` | Swift/Kotlin apps dictate which features they use; one generic builder produces one native library and matching Swift surface from the app's feature selection instead of `50^50` pre-built combinations. |
| 2026-08-12 11:08–11:37 | `digdig` `17541/transcript^10166`, `^10416` | `nmp` | No Python requirement; build a first-class CLI in Rust; questioned requiring a separate committed `nmp.toml` (floated `.nmp.toml` tentatively, later superseded by standard `Cargo.toml` on 2026-11-06); packaging chosen feature crates together lets feature APIs hang off the engine without passing `engine` everywhere. |
| 2026-08-14 07:17 | `digdig` `17748/transcript^2133` | `nmp` | Feature-selected capabilities (including third-party ones) are baked into the app's generated native library at build time; no runtime native plugins. |
| 2026-08-15 07:02 | `digdig` `17736/transcript^40929` | `nmp` | Never swallow bugs or panics behind protective wrappers ("LET IT EXPLODE"), which `fava-cli` enforces via `CARGO_PROFILE_RELEASE_PANIC=abort`. |
| 2026-11-05 22:34–2026-11-06 | `digdig` `49124/transcript^11`, `^121`, `^368` | `fava-new` | Greenlit UniFFI Swift bindings and iOS showcase with no duplicated Rust logic in Swift; selected `"Cargo feature per crate"` (`features = ["uniffi"]` in the app's native `Cargo.toml`). |
| 2026-11-06 10:23 | `digdig` `50726/transcript^229`, `^588`, `^980` | `fava-new` | **Keep consumer-app packaging; clean repository workflow**: `fava-cli swift ./my-app/native --out ./package` keeps its consumer Cargo-package input and Cargo compilation while repository builds/runs use Bazel. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in verified `author: "person"` rulings and owned by `fava-cli` are encoded in the executable BDD suite (`crates/fava-cli/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario executed against the compiled `fava-cli` binary with hermetic temporary workspaces and tool shims (no Xcode cross-compilation required).

### User Story 1 - Validate consumer Cargo inputs and compile selected Apple targets with `panic = "abort"` (Priority: P1)

An app developer invokes `fava-cli swift` pointing at a native Cargo crate directory or its `Cargo.toml` manifest with an `--out` directory and optional `--target` triples. `fava-cli` validates the Cargo manifest and `staticlib` target, resolves a full Xcode developer directory (skipping Command Line Tools directories and clearing Bazel-exported `CC`/`CXX`/`SDKROOT`), and compiles release static libraries with `CARGO_PROFILE_RELEASE_PANIC=abort` for the requested targets (defaulting to `aarch64-apple-ios` and `aarch64-apple-ios-sim`).

**Why this priority**: Consumer Cargo manifest input, Rust-only CLI execution, target selection, panic-abort builds, and clean Xcode toolchain invocation are the entry contract of `fava-cli swift`.

**Independent Test**: Run `fava-cli swift` in temp workspaces with valid crates (directory path and direct `Cargo.toml` path, default and custom targets), missing manifests, virtual workspace manifests, crates without `staticlib`, Command Line Tools `DEVELOPER_DIR` fallback, and missing Xcode.

**Acceptance Scenarios** (`crates/fava-cli/tests/features/cli_and_inputs.feature`):

1. **Given** a consumer native crate `"app-native"` with staticlib `"app_native"` linking projected crate `"fava-primitives"`, **When** `fava-cli swift` packages the crate directory to `"out"` with default targets, **Then** `fava-cli` succeeds, Cargo built `"aarch64-apple-ios"` and `"aarch64-apple-ios-sim"` in release mode with `CARGO_PROFILE_RELEASE_PANIC=abort`, and `xcodebuild` received both target static libraries and a `module.modulemap` declaring `"fava_primitivesFFI"`. *(Maps to `FR-001`, `FR-003`, `FR-004`)*
2. **Given** a consumer native crate `"app-native"` with staticlib `"app_native"` linking projected crate `"fava-primitives"`, **When** `fava-cli swift` packages the crate's `"Cargo.toml"` path to `"out"` for target `"aarch64-apple-darwin"`, **Then** `fava-cli` succeeds and Cargo built only `"aarch64-apple-darwin"` in release mode with `CARGO_PROFILE_RELEASE_PANIC=abort`. *(Maps to `FR-001`, `FR-002`, `FR-003`)*
3. **Given** a missing path `"does-not-exist"`, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"does not exist"`. *(Maps to `FR-002`)*
4. **Given** a virtual workspace manifest with no root package, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"is not a package manifest"`. *(Maps to `FR-002`)*
5. **Given** a native crate with no `staticlib` target, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"has no staticlib"`. *(Maps to `FR-002`)*
6. **Given** `DEVELOPER_DIR` points to Command Line Tools without `xcodebuild` while `xcode-select` points to Xcode, and `CC`, `CXX`, and `SDKROOT` are set, **When** `fava-cli swift` runs, **Then** it succeeds and spawns Cargo and `xcodebuild` with `DEVELOPER_DIR` set to Xcode and `CC`, `CXX`, and `SDKROOT` removed. *(Maps to `FR-006`)*
7. **Given** neither `DEVELOPER_DIR` nor `xcode-select` holds `xcodebuild`, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"no Xcode found"`. *(Maps to `FR-006`)*

---

### User Story 2 - Generate one `Fava` Swift package for the app's feature-selected crates (Priority: P1)

From the built native static library, `fava-cli swift` runs `uniffi_bindgen` with per-crate `uniffi.toml` roots (`omit_argument_labels`, `package_functions`), packages only the `swift/*.swift` files belonging to crates actually linked with UniFFI metadata in the built library, writes `Exports.swift` and `Package.swift` for package `Fava`, assembles `FavaFFI.xcframework`, cleans up temporary headers, and rejects both unprojected static libraries and duplicate Swift filenames across crates.

**Why this priority**: Supporting arbitrary crate combinations in one generated Swift package — applying each crate's `uniffi.toml` visibility/label settings and bundling only linked crates' Swift extensions — is the core reason `fava-cli` exists.

**Independent Test**: Run `fava-cli swift` over a static library carrying real UniFFI binary metadata symbols alongside crates with `uniffi.toml`, `swift/*.swift`, an unlinked crate whose `uniffi` feature is unified in workspace metadata, a library with zero projected crates, and two linked crates sharing a `swift/*.swift` filename.

**Acceptance Scenarios** (`crates/fava-cli/tests/features/swift_packaging.feature`):

1. **Given** a consumer native crate linking `"fava-profile"` (with `swift/FavaProfile.swift`, exported function `"packageProfile"`, and `uniffi.toml` setting `omit_argument_labels = true` and `package_functions = ["packageProfile"]`) alongside an unlinked workspace crate `"fava-unused"` (with `swift/Unused.swift` and workspace-unified `uniffi` feature), **When** `fava-cli swift` packages to `"out"`, **Then** `fava-cli` succeeds, `"Package.swift"` defines package `"Fava"` with Swift 5 `"FavaGenerated"`, Swift 6 `"Fava"`, and binary target `"FavaFFI.xcframework"`, `"Sources/Fava/Exports.swift"` re-exports `"FavaGenerated"`, `"Sources/Fava"` includes `"FavaProfile.swift"` and excludes `"Unused.swift"`, generated `"Sources/FavaGenerated/fava_profile.swift"` declares `"package func packageProfile(_ value: String)"` and no `"public func packageProfile"`, and the temporary `"headers"` directory is removed. *(Maps to `FR-004`, `FR-005`)*
2. **Given** a built static library containing no UniFFI metadata symbols, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"No UniFFI metadata found"`. *(Maps to `FR-004`)*
3. **Given** two linked projected crates `"crate-a"` and `"crate-b"` that both contain `"swift/Shared.swift"`, **When** `fava-cli swift` runs, **Then** it fails with a message containing `"are both named Shared.swift"`. *(Maps to `FR-005`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (First-class Rust CLI accepting a consumer Cargo crate with no Python or extra config file)**: `fava-cli` MUST be a standalone Rust binary whose `swift` subcommand accepts a consumer native Cargo crate directory or `Cargo.toml` path, `--out <dir>`, and repeatable `--target <triple>`, requiring no Python runtime, no `.nmp.toml` catalog, and no consumer Bazel project.
  - Verbatim quotes:
    > "1. ok, let's not require python
    > 2. let's make the first-class nmp cli (in rust)"
    *(2026-08-12 11:37 UTC, `digdig` `17541/transcript^10416`, answering `^10166`: "why is python required at all?" and "is it a good idea to request the users to commit some nmp.toml into their repo? that sounds weird")*
    > "Keep consumer-app packaging; clean repository workflow"
    *(2026-11-06 10:23 UTC, `digdig` `50726/transcript^980`, preserving `fava-cli swift ./my-app/native --out ./package` accepting an app's Cargo project and compiling with Cargo)*

- **FR-002 (Validate consumer Cargo manifest and `staticlib` target)**: `fava-cli swift` MUST verify that the supplied manifest exists, resolves to a root Cargo package (not a virtual workspace), and declares a `[lib]` target with `crate-type = ["staticlib"]`, failing with a clear error otherwise.
  - Verbatim quotes:
    > "Keep consumer-app packaging; clean repository workflow"
    *(2026-11-06 10:23 UTC, `digdig` `50726/transcript^980`)*
    > "2: Option 2 (Cargo feature per crate)"
    *(2026-11-06, `digdig` `49124/transcript^368` — the app's native crate `Cargo.toml` is the single feature declaration)*

- **FR-003 (Compile per-target release static libraries with `panic = "abort"`)**: `fava-cli swift` MUST build each selected `--target` (defaulting to `aarch64-apple-ios` and `aarch64-apple-ios-sim`) via `cargo build --release --target <target> --manifest-path <manifest>` with `CARGO_PROFILE_RELEASE_PANIC=abort` so Rust panics crash instead of being swallowed across FFI or async tasks.
  - Verbatim quotes:
    > "\" For NIP-02 t\" and for anything! there MUST NOT BE ANY FUCKING STUPID PROTECTION, IF THERE'RE BUGS ON THE CALLBACK OR WHATEVER LET IT EXPLODE!"
    *(2026-08-15 07:02 UTC, `digdig` `17736/transcript^40929`)*
    > "/goal make the swift bindings using ffi or uniffi or whatever is called, use digdig to read my preferences in terms of behavior of how I expected nmp / fava to behave in terms of makign iOS apps that are powered by it."
    *(2026-11-05 22:34 UTC, `digdig` `49124/transcript^11`)*

- **FR-004 (Feature-selected UniFFI binding generation for any chosen crate set)**: `fava-cli swift` MUST generate UniFFI Swift sources and C headers (one `<crate>FFI` C module per projected crate in `module.modulemap`) for whichever projected crates are linked into the built static library, and MUST fail if zero projected crates are linked.
  - Verbatim quotes:
    > "the a for x and b for y has beaten us in the past many times -- why isn't it UniFFI for everything? shouldn't iit be?"
    > "we already decided on going with the uniffi universal approach - if that's the \"go/no-go\" decision/benchmark that you are talking about"
    *(2026-06-29, `digdig` `7800/transcript^10`, `^19`)*
    > "this makes no sense, obviously swift/kotlin apps also need this -- but furthermore, do swift/kotlin apps don't get to dictate what features of nmp they want to use?"
    > "wrt point 3 -- I gave you nip29 just as a fucking example -- are you telling me we need to do all this shit on a case by case basis? and what? build 50^50 combinations of different modules? what you are saying makes zero fucking sense"
    > "nah, your first idea was right, I was just curious, these 5 alternatives are bad"
    *(2026-08-11 10:51–11:45 UTC, `digdig` `17541/transcript^170`, `^372`, `^491`)*
    > "ah ok, yes, that's correct then"
    *(2026-08-14 07:17 UTC, `digdig` `17748/transcript^2133`, accepting feature-selected native library builds over runtime native plugins)*

- **FR-005 (Unified `Fava` Swift package with linked crates' Swift extensions and `uniffi.toml` config)**: `fava-cli swift` MUST assemble one Swift package named `Fava` (`Package.swift`, `FavaFFI.xcframework`, `Sources/FavaGenerated/`, `Sources/Fava/Exports.swift`, and top-level `swift/*.swift` files from only the crates whose UniFFI module appears in the built static library), supply crate roots so each crate's `uniffi.toml` applies (including `package_functions` visibility so feature APIs hang off `fava` with one door), and fail on duplicate `swift/*.swift` filenames across linked crates.
  - Verbatim quotes:
    > "6. Wouldn't nmp.groups() mean that we need to make nmp aware that there's such a thing called \"groups\"? Or because we are packaging the binary with the features we want during`nmp prepare` (or whatever it ends up being called) we can actually do that without coupling nmp core with nip29 (and other crates, nip29 is just an example; we want to avoid having to pass around engine = ... in a million places beyond nip29 obviously)"
    *(2026-08-12 11:37 UTC, `digdig` `17541/transcript^10416` #6, following `^10166` #6)*

- **FR-006 (Full Xcode developer-directory resolution and Bazel C-toolchain isolation)**: `fava-cli swift` MUST pick the first directory from `DEVELOPER_DIR` then `xcode-select --print-path` that contains `usr/bin/xcodebuild` (failing clearly if none exists) and MUST remove `CC`, `CXX`, and `SDKROOT` before invoking Cargo or `xcodebuild`, so invoking `fava-cli` through `tools/bazelw` works without manual environment overrides.
  - Verbatim quotes:
    > "go for it"
    > "Keep consumer-app packaging; clean repository workflow"
    *(2026-11-06 10:12 & 10:23 UTC, `digdig` `50726/transcript^588`, `^980`; `docs/specs/swift-bindings.md` A14)*

### Key Entities

- **Consumer Native Crate**: A Cargo package with `[lib] crate-type = ["staticlib"]` listing the app's chosen `fava-*` crates with `features = ["uniffi"]`.
- **UniFFI Bindgen Config**: A temporary TOML file mapping crate names to crate root directories (`[crate-roots]`) so `uniffi_bindgen` loads each crate's `uniffi.toml`.
- **`Fava` Swift Package**: The generated directory containing `Package.swift`, `FavaFFI.xcframework`, `Sources/FavaGenerated/` (Swift 5 UniFFI output), and `Sources/Fava/` (Swift 6 hand-written crate extensions plus `Exports.swift`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-cli` or encoded in its BDD suite:

- **`.nmp.toml` / custom capability catalog file**: Questioned 2026-08-12 (`17541/transcript^10166` #3), floated tentatively (`^10416` #3), and superseded in `fava2` on 2026-11-06 (`49124/transcript^368`, `50726/transcript^980`) by the native crate's standard `Cargo.toml` with per-crate `features = ["uniffi"]`.
- **Python runtime or shell packaging scripts (`scripts/nmp-native`)**: Rejected 2026-08-12 (`17541/transcript^10166` #1–2, `^10416` #1–2).
- **Manual `uniffi` glue, hand-written C ABI, or post-hoc Swift text rewriting**: Hand-written C ABI abandoned in favor of UniFFI (`7800/transcript^10,^19`, 2026-06-29; `3cf1e2f9`, 2026-07-02); `fava-cli` neither generates hand-written glue nor rewrites generated Swift text (`docs/specs/swift-bindings.md` A20; `49124/transcript^2358,^2387`).
- **Requiring consumer apps to supply a Bazel project**: Rejected 2026-11-06 (`50726/transcript^980`).
- **Pre-built `50^50` feature combinations or runtime native plugins**: Rejected 2026-08-11 (`17541/transcript^372,^491`) and 2026-08-14 (`17748/transcript^2133`).
- **Xcode `.xcodeproj` generation or Android/Kotlin packaging inside `fava-cli swift`**: Out of scope for the `swift` subcommand (`crates/fava-cli/README.md`).
- **Per-crate projections, shared Tokio runtime, SwiftUI wrappers, or Nostr domain logic**: Owned by `fava-uniffi`, `fava`, `fava-feed`, `fava-profile`, `fava-follows`, `fava-blossom`, and other domain crates.

---

## Flagged Gaps (Plan `013` — Tracked, Not Yet Fixed in `src/`)

Two concrete defects in `crates/fava-cli/src/swift.rs` are tracked in `specs/013-blossom-cli-and-e2e-hardening/spec.md` and are NOT yet fixed on this branch (so they are not asserted as passing in the current BDD suite):

1. **`bindgen_config` drops external git/registry `fava-*` `uniffi.toml` files (`crates/fava-cli/src/swift.rs:180-200`)**:
   - *Defect*: `bindgen_config` filters `metadata.packages` with `package.source.is_none()`. Any consumer app outside the `fava2` workspace that depends on `fava-*` crates via git or a Cargo registry (`package.source.is_some()`) silently loses all `fava-*` `uniffi.toml` files (`omit_argument_labels` and `package_functions` visibility).
   - *Planned fix (Plan `013` FR-003)*: Scope `[crate-roots]` to `native`'s resolved dependency graph filtered by `root.join("uniffi.toml").is_file()`, with normalized crate-name collision detection.
2. **Non-atomic `std::fs::remove_dir_all(out)` destroys working output on mid-run failure (`crates/fava-cli/src/swift.rs:42-68`)**:
   - *Defect*: `package()` deletes `out` before `generate()`, `swift_files()`, `create_xcframework()`, and `Package.swift` complete, leaving the developer with no working Swift package if any later step fails.
   - *Planned fix (Plan `013` FR-004)*: Stage all outputs in a sibling temporary directory inside `out`'s parent and swap into `out` atomically only after every step succeeds.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following details exist in `crates/fava-cli/src/swift.rs` as agent-chosen implementation mechanics (`docs/specs/swift-bindings.md` A14, A20) rather than explicit user rulings:

1. **Swift 5 / Swift 6 two-target split (`FavaGenerated` + `Fava` + `Exports.swift`)**: Chosen because UniFFI 0.32.2's async callback glue fails Swift 6 concurrency checking.
2. **Deployment target floors (`IPHONEOS_DEPLOYMENT_TARGET=17`, `MACOSX_DEPLOYMENT_TARGET=14`)**: Chosen as the minimum versions supporting SwiftUI `@Observable`.
3. **Patched `third_party/uniffi_bindgen` `package_functions` key**: Temporary repository patch until upstream UniFFI adds top-level function access-level configuration.
4. **Nested directories and non-`.swift` files inside `<crate>/swift/`**: Covered by unit tests in `crates/fava-cli/src/swift/tests.rs` (only top-level `*.swift` regular files are copied).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements owned by `fava-cli` (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-cli/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded items (`.nmp.toml`, Python wrappers, manual C ABI/glue), out-of-crate responsibilities, or slow Xcode/iOS cross-compilation.
- **SC-003**: `cargo test -p fava-cli --test bdd`, `rustfmt --edition 2024 --check crates/fava-cli/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-cli --test bdd -- -D warnings` pass cleanly, and `crates/fava-cli/BUILD.bazel` defines a matching `rust_test(name = "bdd", ...)` target.
