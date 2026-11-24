# Swift binding infrastructure and example apps

Reviewed at `c64ee034`. `fava-cli` builds a Swift package from the app's native crate.
`fava-uniffi-macros` places its exported Rust calls on the runtime owned by `fava-uniffi`, which
also supplies the live-value transport and Swift observation adapter. The two app bridges select
their own features. Their Swift screens own presentation, directory choice and user interaction.
The project specifies one projection beside each Rust owner, with shared binding machinery and
no separate product behavior in the projection. [Projection decision](../../../docs/specs/swift-bindings.md#L318-L355) ·
[Shared runtime](../../../docs/specs/swift-bindings.md#L503-L518) ·
[Example scope](../../../docs/specs/swift-bindings.md#L1236-L1250)

## New findings

- [The profile screen opens the same author twice](../findings/platform/profile-screen-opens-the-same-author-twice.md)
- [The first native library decides the Swift interface for all targets](../findings/platform/first-library-decides-all-swift-slices.md)
- [The packager can lose a declaring crate's Swift configuration](../findings/platform/packager-guesses-projection-owner.md)
- [The corrupt key test writes outside the path the app reads](../findings/platform/corrupt-key-test-writes-a-different-path.md)
- [A scroll measurement can report negative elapsed time](../findings/platform/scroll-clock-drops-the-date.md)
- [The warm scroll test depends on another test's process memory](../findings/platform/warm-scroll-depends-on-test-process-state.md)
- [The Swift experiment can close a request before sending it](../findings/platform/native-relay-close-overtakes-request.md)
- [The Swift scenario runner accepts tables it never checks](../findings/platform/native-relay-runner-ignores-extra-step-tables.md)

The earlier output-replacement, publication presentation, and device evidence findings still
apply. The app's display classification and the binding's loss of typed publication outcomes
are separate. It is possible for an app to guess the wrong outcome despite accurate data, and
for a projection to conceal distinctions the Rust owner already knows.
[Output replacement](../../examples-and-proof/swift-package-is-replaced-before-it-is-ready.md) ·
[Group classification](../../examples-and-proof/group-app-guesses-the-relays-answer.md) ·
[Phone evidence](../../examples-and-proof/phone-scroll-proof-is-incomplete.md) ·
[Publication review](publication.md)

## Rust production operations

Nine tracked Rust source files across the five packages comprise six implementation files and
three test files. Syntax ranges below account for all 26 authored Rust functions and methods in
the implementation and 33 in tests. Both native bridge roots have zero authored callable
bodies. Separately read the macro template bodies, generated call boundaries and the three
build helpers. The source count excludes generated Swift and Rust exports.

| Authored source | Operations and live paths | Judgment |
| --- | --- | --- |
| [Command](../../../crates/fava-cli/src/main.rs#L1-L47), 1 | `main` parses the package request, output and repeatable targets, then dispatches to `package`. | This is the public CLI boundary. Its defaults provide the simulator and device builds without separate commands. |
| [Packaging and product discovery](../../../crates/fava-cli/src/swift.rs#L1-L100), 3 | `package`, `manifest_path`, `staticlib_name`. `package` owns the sequence of resolving the native library, building targets, assembling output and publishing the package. | App feature selection belongs in the native manifest. The output has one package owner. It removes the old output before generation succeeds and takes bindings only from the first target. |
| [Toolchain and native build](../../../crates/fava-cli/src/swift.rs#L102-L174), 4 | `developer_dir`, `choose_developer_dir`, `xcode_command`, `build`. Hands a consistent Xcode developer directory to native compilation and framework assembly. | Keep the Xcode selection with packaging. Bazel can legitimately use Command Line Tools for its host build. The explicit handoff prevents installing a second product runtime or a separate native behavior. |
| [Configuration and generated files](../../../crates/fava-cli/src/swift.rs#L176-L253), 3 | `bindgen_config`, `generate`, `module_map`. Resolves configuration, calls the generator, gathers Swift and C outputs, and exposes each generated header as a C module. | One generator invocation describes the linked API. The roots lookup guesses owner identity and silently omits non-path package config. Generating one consolidated C module map has a job when the package contains multiple headers. |
| [Framework and Swift package](../../../crates/fava-cli/src/swift.rs#L255-L347), 4 | `create_xcframework`, `package_swift`, `exports_swift`, `swift_files`. Native binary slices, language modes, public Swift target and owner-provided companion files. | The generated Swift 5 target and Swift 6 companion target have separate build requirements. One import exposes the result. The repeated crate-name guess can misassociate companion Swift. Same file-name rejection prevents overwriting different companions only within the set it discovers. |
| [Shared bridge and value encoding](../../../crates/fava-uniffi/src/lib.rs#L1-L77), 0 outside macro bodies | Reexports, binding scaffolding, one 32-byte private key representation and `by_value!` template. The template's `lower`, `write`, `try_lift`, `try_read` use the existing object converter. | Keep one format boundary. A key becoming a Swift `Data` is transport, while a signer still decides which key values it can use. The lower/write and lift/read pairs serve different UniFFI channels. |
| [Runtime entry](../../../crates/fava-uniffi/src/lib.rs#L79-L111), 3 | `runtime`, `enter`, `in_runtime`. Stores the process runtime and enters it for a synchronous call or for each poll of an asynchronous call. | One runtime has a demonstrated job across independent foreign callers. Entering a future on each poll and spawning an owned listener task are distinct responsibilities. |
| [Listeners and the live-value template](../../../crates/fava-uniffi/src/lib.rs#L113-L231), 4 outside macro bodies | `LiveListener::changed`, `Listening::drop`, `listening`, `listen`. `live!` adds three template bodies for `new`, `snapshot`, and `listen` over ordinary `fava-live` values. | One task keeps the change cursor and foreign listener until `Listening` drops. A feed's indexed change list and an ordinary wake carry different information. The template arms its ordinary cursor before a Swift initial read and supplies no product selection rule. |
| [Export generator](../../../crates/fava-uniffi-macros/src/lib.rs#L1-L63), 4 | `export`, `enter_function`, `enter_methods`, `enter`. Syntax inspection chooses a free function or implementation, then applies the same synchronous/asynchronous wrapping. | The separate procedural-macro crate is the compiler-required host unit. Both function forms use one body wrapper. It rejects other declarations; the foreign callback trait itself uses plain UniFFI because it has no bodies for the runtime wrapper. |
| [Group native bridge](../../../examples/fava-groups/crates/fava-groups-native/src/lib.rs#L1-L15) · [Showcase native bridge](../../../examples/fava-showcase/crates/fava-showcase-native/src/lib.rs#L1-L21), 0 | Reexport the selected feature crates and link scaffolding. `fava-cli` consumes the resulting static library. | No second group, follows, routing, feed or account rule. The two manifests choose distinct app capabilities, so combining them would make both packages carry dependencies one app does not use. |

## Swift application and proof sources

| Authored source | Operations and state | Judgment |
| --- | --- | --- |
| [Live adapter](../../../crates/fava-uniffi/swift/Live.swift#L1-L58) | Two `LiveSource` requirements, `Observed` initialization and reread, `Wake.changed`, and the shared signposter. `Observed` stores a snapshot and listener token. `Wake` holds the view weakly and moves delivery onto the main actor. | A real UI projection is needed to wake SwiftUI. It uses Rust's retained value and does no event selection. Initial listener installation precedes snapshot. The plain live adapter and feed-rows adapter share the ownership pattern but carry different payloads. |
| [Group root](../../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L4-L80) | `FavaGroupsApp.body`, `GroupRoot.body`, `open`. Holds form, launch, and currently selected connection state. | The app decides which group to open and remembers the form inputs. Network and signer behavior stay in the library calls. `started` prevents the launch inputs from being applied again when the view returns. |
| [Group connection](../../../examples/fava-groups/ios/Sources/FavaGroupsApp.swift#L82-L140) | `GroupConnection.init`, `signer`, configuration `errorDescription`. Chooses a store directory, opens standard adapters, imports or creates an account and logs in. | Key storage and test-only directory selection are app jobs. The key parser and generation are already shared across the platform. The synchronous setup on the UI path remains an observed-performance question from the earlier proof. |
| [Group read and detail](../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L4-L142) | Initializes `GroupScreen`, holds feed and metadata, draws `body`, identifies sheets, renders message `body`/author/date and connection details. | `fava-simple-groups` owns selected filters and group metadata, `fava-feed` owns paging, and the app chooses presentation. Rendering a relay string is separate from relay selection. |
| [Group publishing](../../../examples/fava-groups/ios/Sources/GroupScreen.swift#L144-L249) | Purpose title/submit, text trimming, form and `submit`, live result init and body. | One form serves message and join while the group module applies group routing and creates the join draft. The app's terminal/non-acceptance classification needs an exact lifecycle outcome. |
| [Showcase assembly](../../../examples/fava-showcase/ios/Sources/ShowcaseApp.swift#L4-L66) | Seed, directory, saved key and Fava initialization closures, then app body. | The example owns account fallback and concrete router inputs. It uses library contents, routers and store adapters. Its key persistence has different behavior from group app's automatic signer creation. Keep those app choices separate. |
| [Showcase navigation and account](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L5-L68) | `Tabs.body`, `Home.body`, account init and body, and key creation from the account action. | Session signing willingness and current key come from Rust. Swift owns tabs, account prompts, file write and error display. A file persistence API is not needed simply because both examples use local files. |
| [Showcase reads](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L70-L173) | Notes list init/body, note row body, author name init/body, profile screen init/body, relay screen init/body. | Feed order, paging and profile names remain with their appropriate crates. The profile detail creates two identical profile lookups. The relay count is a library observer, not a second count in Swift. |
| [Showcase publishing](../../../examples/fava-showcase/ios/Sources/Tabs.swift#L175-L241) | Compose body and publication action, publication status init/body. | Uses normal event construction and publication. Swift displays the state rather than sending a second relay command. Group and showcase submit related lifecycle operations but intentionally build different events and use different targets. |
| [Group UI tests](../../../examples/fava-groups/ios/UITests/FavaGroupsUITests.swift#L4-L205) · [Group verifier](../../../examples/fava-groups/ios/verify.py#L15-L150) | Tests validate form, group read, publication, receive, relaunch, outsider refusal, join and accessible presentation. The fixture owns consumer launch; the Python verifier starts the independent relay reader, awaits and checks the live event, publishes from a separate client, stops its children, and verifies counts and stored outsider results. | The independent read is a different source of evidence from the app's own result. Test Env wiring isolates the proof and leaves protocol policy at the relay. The verifier deliberately requires this named set of four tests; it cannot establish broader relay behavior. |
| [Showcase UI tests](../../../examples/fava-showcase/ios/UITests/ShowcaseUITests.swift#L6-L166) | Launch, directory and screen helpers, settling request counts, Home/profile, close-on-exit, key creation/publish/relaunch and a corrupt input case. | The UI reads the library's displayed request count and uses bounded waits. The corrupt fixture writer and app do not resolve the same path. Reported UI evidence is subject to that setup mismatch. |
| [Scroll test](../../../examples/fava-showcase/ios/UITests/ScrollUITests.swift#L14-L126) · [Signpost reader](../../../examples/fava-showcase/measure/signposts.py#L22-L137) | Pages the feed, flings, records metrics and app phases from cold and warm cache. The reader parses logs, derives units, pairs starts/ends, selects phase windows and computes summaries. | The test owns movements and proof, while Rust owns the feed. Warm state is passed through test process memory. The parser can turn a valid elapsed span negative across midnight. |

## Build and consumer checks

- `fava-cli` is consumed by both app READMEs and by the documented macOS fixtures. It has one
  Rust binary target and two configured test targets. Its 14 test/helper operations cover
  roots/config, companion sources, toolchain selection, package language modes and the actual
  generated visibility of profile/follows functions. The visibility test drives the patched
  generator and fixture library. It does not build and import a full iOS package.
  [CLI targets](../../../crates/fava-cli/BUILD.bazel#L1-L47) ·
  [CLI tests](../../../crates/fava-cli/src/swift/tests.rs#L12-L248) ·
  [Generated visibility](../../../crates/fava-cli/swift_visibility_test.rs#L12-L64)
- `fava-uniffi` is consumed by app-facing feature crates and the test fixtures. Its 19 authored
  test/helper operations cover synchronous and asynchronous runtime entry, changes before/after
  registration, listener abort and close, and boundary value representation. Macro behavior is
  tested by these downstream exports rather than a second runtime test. The Rust feed bridge
  uses `listening` for its payload delivery, so Rust retains that listener's task in the same
  concrete owner. [Runtime tests](../../../crates/fava-uniffi/src/tests.rs#L11-L248) ·
  [Feed binding](../../../crates/fava-feed/src/uniffi.rs#L104-L119) ·
  [Macro build](../../../crates/fava-uniffi-macros/BUILD.bazel) ·
  [Shared build helpers](../../../tools/uniffi.bzl#L14-L32)
- The native app crates opt into the ordinary projected components through Cargo. The showcase
  has a Swift-feature-only Bazel library equivalent. The group native bridge is Cargo-only.
  Xcode project definitions bind each app to its own local generated `Fava` package and UI
  target. Host test success cannot prove these iOS targets launch. The group relay sidecars
  document proof deployment, separately from app and library rules.
  [Group manifest](../../../examples/fava-groups/crates/fava-groups-native/Cargo.toml) ·
  [Showcase manifest](../../../examples/fava-showcase/crates/fava-showcase-native/Cargo.toml) ·
  [Showcase Bazel build](../../../examples/fava-showcase/crates/fava-showcase-native/BUILD.bazel) ·
  [Group project](../../../examples/fava-groups/ios/project.yml) ·
  [Showcase project](../../../examples/fava-showcase/ios/project.yml) ·
  [Group relay proof setup](../../../examples/fava-groups/relay/README.md)

## Independent Swift relay experiment

The user authorized an experiment in one relay responsibility. The two implementations share a
feature file so their relay request behavior can be compared. The native Swift code does not
link the library's Rust or Swift projection, and the apps do not use it. Reimplementing request
sharing twice is the experiment's purpose. This becomes a maintenance cost if both implementations
become product code. The current result gives no basis to move a production owner.
[Authorized scope](../../../docs/specs/native-contract-experiment.md#L5-L44) ·
[Earlier finding on bounded evidence](../../examples-and-proof/native-relay-proof-is-narrow.md)

| Authored source | Operations and state accounted for | Judgment |
| --- | --- | --- |
| [Package.swift](../../../spikes/native-relay-contract/swift/Package.swift#L1-L12) | One macOS 15 Swift 6 package declaration. Makes `relay-scenarios` an executable over internal library target `NativeRelay`, without external dependencies. | The package boundary enforces independent implementation. It supplies a host test executable and no mobile integration. |
| [Filter and wire interfaces](../../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift#L1-L41) | `Filter.init`, `covers`, `merged` (three bodies). Typed request/close messages, one transport operation and two clock requirements. | The actor decides which filter can cover another and when pending filters can be unioned. The clock decides only time. The Swift filter uses only kinds, authors and limit; Rust also handles vectors of filters, other fields and reconnect behavior. |
| [Request and actor entry](../../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift#L43-L102) | `Request.init`, `cancel`, `RelayRequests.init`, `request` (four bodies). A request value captures an async release for one holder. The actor owns holder/wire IDs, groupability, sharing decisions and pending filters. | Swift cancellation is explicit and copies share one holder; Rust drops a held `Req`. This is a legitimate difference in lifecycle mechanisms provided the same release changes reach the relay. Swift scans wire entries in sorted order and can share already-written coverage; the Rust owner has a larger search, repartition and reconnect contract. |
| [Release and write timing](../../../spikes/native-relay-contract/swift/Sources/NativeRelay/RelayRequests.swift#L104-L152) | `release`, `schedule`, `writePending`, `settle` (four bodies). Releases remove holds and set a first pending deadline. Timer collects typed open and close messages, then awaits transport. `settle` waits for the captured due timer. | Keeping the pass planner in the actor and the transport injected is a useful boundary. Within each batch requests precede closes; suspended writes across batches are not serialized. The barrier is an experimental API for the test runner. It does not model a socket or acknowledge protocol delivery. |
| [Swift fixtures and parser](../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L1-L80) | `ManualClock.sleep/advance`, `RecordingTransport.send`, failure `description`, `require`, `parse` (six bodies). Holds clock sleepers, emitted messages, parsed backgrounds, and per-step rows. | Real request combination is absent from the fixture. The parser is intentionally small and rejects undefined step text, but sometimes accepts unused table rows. The immediate recording transport leaves suspended writes untested. |
| [Swift scenario bindings](../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L82-L207) | `reqs`, `closeCount`, `advance`, `advanceWindow`, `request`, `run` (six bodies). Holds named requests, measured wire IDs and origin. Dispatches shared text to native calls and reads assertions from emitted traffic. | The adapter chooses the controlled clock and expected filter values, without enforcing request sharing. Literal five-millisecond setup and assertion are tied to this feature. Rust checks its runtime state and uses a completed relay-work probe in addition to inspecting the wire log. |
| [Shared Swift entry](../../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L209-L244) · [Rust entry](../../../crates/fava-relay/tests/bdd.rs#L361-L370) | `Main.main` and `execute` (two Swift bodies) parse the supplied feature, create a world per scenario, and fail on any failed scenario. Rust Cucumber loads that same feature in its fixtures directory through Bazel. | The same 35 steps reach independent adapters. They cover a pending author union, shared/final releases, different limited filters and independent non-groupable demand. The Swift success count covers what its dispatch actually checks; it is not proof of parser completeness or full contract parity. |

This accounts for 11 operation bodies plus three protocol requirements in the Swift owner, 14
bodies in the runner, and the package declaration. Their README supplies the build and shared
feature entry commands. The Rust binding owns paused time, a private setup request and flush
probes removed from the captured scenario traffic. Using a real `fava-relay` with a mock
transport gives its implementation broader internal behavior than the Swift fake connection,
but the four shared scenarios exercise the same named output cases.
[Experiment commands](../../../spikes/native-relay-contract/README.md#L48-L59) ·
[Canonical feature](../../../crates/fava-relay/tests/features/request_grouping.feature#L1-L42) ·
[Rust fixture and barrier](../../../crates/fava-relay/tests/bdd.rs#L69-L147) ·
[Rust production wire writes](../../../crates/fava-relay/src/relay.rs#L1194-L1303)

Fresh host runs at `c64ee034` passed four scenarios and 35 steps in both the XcodeBuildMCP-built
Swift runner and the `//crates/fava-relay:bdd` Bazel target. The two extra reproductions used a
temporary Swift harness and modified feature copy, respectively. No actual WebSocket, device,
full-filter or maintenance-cost comparison was performed for the experiment.

## Verification and limits

- Fresh default Bazel tests for `//crates/fava-cli/...`, `//crates/fava-uniffi/...`, and
  `//crates/fava-uniffi-macros/...` passed all three applicable targets. The generated Swift
  visibility target was skipped because this configuration does not enable it.
- With `--//:uniffi` the same targets passed all four tests including generated visibility, and
  `//examples/fava-showcase/crates/fava-showcase-native:native` built. This run generated Swift
  declarations for the visibility assertion. It did not compile an app package or run Apple UI.
- The measurement parser returned a negative conversion on the two synthetic timestamps in the
  clock finding. The Swift relay experiment's two additional observations were also reproduced.
  The other five observations are source findings. Neither simulator, phone,
  live relay, alternate native target packaging, nor the group's Cargo-only native bridge was
  run afresh. Existing proof documents were read as evidence for what their runs measured.
  [Prior device scroll results](../../../docs/measurements/swift-showcase-scroll-device.md) ·
  [Prior group proof](../../../docs/measurements/nip29-iphone-proof.md)
