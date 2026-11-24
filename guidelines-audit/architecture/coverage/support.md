# Test support, benchmarks, and fixture ownership

Reviewed at `c64ee034`. Test data, measurement workloads, and controlled relay faults belong in
support and fixture code. Event construction, signing, store operations, and application reads
still go through the library. The review followed each of the eight packages from its entry
points, including the Swift callers and the fixture scripts that have no Rust entry point.
[Inventory](../inventory.md#rust-source-checklist) · [Verification design](../../../docs/specs/verification.md#L1033-L1056)

## Findings

- [The delivery benchmark checks a total that cannot identify a missed observer](../findings/support/delivery-benchmark-counts-callbacks-without-checking-delivery.md)
- [A misspelled delivery benchmark store is printed as if it ran](../findings/support/delivery-benchmark-label-can-claim-the-wrong-store.md)
- [Several helpers repeat the same store that discards publications](../findings/support/no-op-publication-store-is-repeated.md)
- [Three fixture relays maintain copies of their WebSocket reader](../findings/support/fixture-relays-copy-their-websocket-machinery.md)
- [Two cleanup checks rebind an arbitrary port instead of the one the child used](../findings/support/lifetime-check-rebinds-a-different-port.md)
- [The Swift feed benchmark loads notes through local publication](../findings/support/swift-feed-benchmark-uses-local-publications.md)
- [Rewriting corpus tags forces an unrelated event content copy](../findings/support/corpus-tag-rewriter-forces-an-event-content-copy.md)

## Authored Rust coverage

The source inventory has **95 authored functions and methods in 11 Rust files**. The first table
accounts for 82 operations in benchmark, fixture, or utility implementations. The next table
accounts for the other 13 test and helper operations. The separate ordinary-relay package has a
declaration-only Rust file and no authored callable. Counts include trait implementations and
exclude macro-generated bindings. None of these packages is a production fava owner.

| Source range and operations | Work and state covered | Ownership judgment |
| --- | --- | --- |
| [`fava-test-support`](../../../crates/fava-test-support/src/lib.rs#L16-L51), 5 | `TestAccount::new`, `public_key`, `signer`, `sign`, `note`. Maps repeatable test names to keys and creates signed events at fixed times. | Test identities are a fixture concern. Signing delegates to `fava-signer-local`. The prepared-event signature path deliberately preserves the event being exercised. Construction of an ordinary note uses `fava-event-builder`. |
| [Allocation and cache counters](../../../crates/fava-delivery-bench/src/main.rs#L24-L104), 12 | Three `GlobalAlloc` hooks, nine `EventCache` methods. Tracks requested live bytes and timed calls while forwarding all cache policy. | Counting wraps the actual cache. The worker-facing write counter measures the write call, while last-row visibility is a separate backend check. |
| [Delivery workload](../../../crates/fava-delivery-bench/src/main.rs#L106-L236), 8 | `Rng::{next,below}`, `World::pk`, `filters`, `corpus`, `relays_of`, `pace_sleep`, `pct`. | Scenario dimensions, repeatability, local-versus-relay input, and presentation units are benchmark choices. The benchmark uses the shared filter rule as a forecast for observation routing. |
| [Delivery setup and execution](../../../crates/fava-delivery-bench/src/main.rs#L238-L515), 4 | `setup`, `Timed::new`, `run`, `main`. Creates one isolated cache, registers many observations, drives worker input, waits for callbacks and the stored tail, and reports. | The explicit boundaries are useful. Store argument and output disagree on unknown names. A callback total does not establish every observer received the intended event. |
| [Native crossing data and live source](../../../crates/fava-uniffi-bench/src/lib.rs#L64-L130), 9 | Five functions returning fixed event handles, records, or numbers, `Tick::number`, and `Ticker::{new,live,tick}`. | Static payload comparisons and caller-created live changes are separate workloads. `fava-live` owns change delivery. |
| [Native feed rig](../../../crates/fava-uniffi-bench/src/feed_rig.rs#L16-L111), 9 | Two discard-store methods and `FeedRig::{make,arrive_now,new,load,feed,prepare,arrive}`. Holds test account, timestamp and prepared sequence. | The rig prepares signatures before measurement and uses the public local publication path. The temporary store repeats other test scaffolds. Its input source must be described correctly. |
| [Sample command options](../../../examples/crates/event-samples/src/lib.rs#L39-L115), 7 | Two `parse` methods, argument/value helpers, two usage strings, and `create_parent`. | Different commands own their options. The shared numeric and path details already have one implementation. |
| [Author schedule and corpus](../../../examples/crates/event-samples/src/lib.rs#L128-L372), 10 | `AuthorSchedule::{new,author}`, `splitmix64`, `signer`, `RealTemplates::{open,next}`, `synthetic_template`, `rewrite_tags`, `replace_tag_value`, `sign_events`. | Distribution, template cycling, and reference replacement belong to this corpus. Real input verifies with the library before reuse. The owned-template flow copies event content that its tag helper never uses. |
| [Verified sample collection](../../../examples/crates/event-samples/src/lib.rs#L375-L630), 8 | `VerifiedAppender::{create,total,append,finish}`, two discard-store methods, `fetch_events`, `fetch_until_done`. | File-wide identity and per-relay counts serve different questions. Collection uses public subscriptions and admits verified events through the ordinary library. End-of-history keeps the live subscription open. The collection deadline belongs to the command. |
| [Fetch binary](../../../examples/crates/event-samples/src/bin/fetch_events.rs#L7-L34) · [sign binary](../../../examples/crates/event-samples/src/bin/sign_events.rs#L1-L12), 2 | Both `main` functions connect option parsing to the tool and print reports. | Network transport setup and output belong to the binaries. No new library routing, signing, or verification path. |
| [Relay dependency declaration](../../../fixtures/nostr-rs-relay/src/lib.rs#L1), 0 | Manifest pins a relay in a separate workspace. Bazel builds and patches the executable. | Isolation avoids importing the fixture's dependency graph into fava. The package supplies metadata and has no competing relay server body. [Fixture manifest](../../../fixtures/nostr-rs-relay/Cargo.toml) · [Bazel patch and lockfile input](../../../MODULE.bazel#L24-L58) · [Executable alias](../../../BUILD.bazel#L7-L10) |
| [App-flow native bridge](../../../fixtures/swift-fava/src/lib.rs#L5-L31), 1 | Exports the ordinary app components and `list_of_feed` as snapshot comparison input for the test. | The test needs an independent snapshot to compare with the accumulated feed steps. The whole-list helper stays out of library and app surfaces. |
| [Pipeline native bridge](../../../fixtures/swift-pipeline/src/lib.rs#L15-L84), 7 | Event construction, `Source::{new,live,publish}`, sample event, runtime spawn and delayed text. | An unsigned event with fixed fields is enough to check conversion and waking. Timer and spawn helpers exercise runtime entry. They establish no event acceptance or network behavior. |

| Source range and operations | Tests covered |
| --- | --- |
| [`e2e-support` test driver](../../../examples/crates/e2e-support/tests/ordinary_checks.rs#L6-L60), 6 | Runfile, relay, temporary directory and assertion helpers. Two tests invoke shared lifetime checks and standalone start/cleanup checks. They depend on actual declared relay and helper runfiles. [Bazel target](../../../examples/crates/e2e-support/BUILD.bazel) |
| [`event-samples` tests](../../../examples/crates/event-samples/src/lib.rs#L643-L846), 7 | Output versus relay counts, temporary path and parse helpers, valid signatures and references, million-item author distribution, rejected input, and a relay closing without any event. Shared `fava-test-support` and `fava-transport-mock` make the test setup, not alternate product paths. [Bazel targets](../../../examples/crates/event-samples/BUILD.bazel) |

## Swift, script, and build coverage

| Surfaces read | Entry points, boundaries, and proof |
| --- | --- |
| [`fava-uniffi-bench` package](../../../crates/fava-uniffi-bench/Package.swift) · [crossing program](../../../crates/fava-uniffi-bench/Sources/crossing-bench/main.swift) · [tick projection](../../../crates/fava-uniffi-bench/swift/LiveTick.swift) · [native build](../../../crates/fava-uniffi-bench/BUILD.bazel) | Fixed-value boundary timings, one or many observers on one live value, observed feed array updates versus a counting-only listener, and standalone ID comparisons. Separate fixture listeners intentionally count or apply different things. ID comparisons approximate list work without constructing a list or measuring a phone. `LiveTick` adapts the generated label without introducing another listener owner. |
| [`swift-fava-native` package](../../../fixtures/swift-fava/Package.swift) · [app flow](../../../fixtures/swift-fava/Tests/SwiftFavaTests/AppFlowTests.swift) · [feed steps](../../../fixtures/swift-fava/Tests/SwiftFavaTests/FeedRowsTests.swift) · [rendered view](../../../fixtures/swift-fava/Tests/SwiftFavaTests/FeedScreen.swift) · [held/live lifecycle](../../../fixtures/swift-fava/Tests/SwiftFavaTests/HeldLiveTests.swift) · [support](../../../fixtures/swift-fava/Tests/SwiftFavaTests/Support.swift) | App setup, signer-required behavior, publication and a second instance reading back from a relay. Other tests accumulate steps against the whole feed, exercise late listening, hold and release objects across view changes, and host/render rows and author labels. `until` uses change notification plus a deadline. The screen's pixel checks cannot establish device scrolling performance. The Bazel static library supplies compiler-generated binding metadata, while the Swift package owns these runtime tests. [Build](../../../fixtures/swift-fava/BUILD.bazel) · [Run scope](../../../fixtures/swift-fava/README.md) |
| [`swift-pipeline-native` package](../../../fixtures/swift-pipeline/Package.swift) · [pipeline tests](../../../fixtures/swift-pipeline/Tests/SwiftPipelineTests/PipelineTests.swift) · [event projection](../../../fixtures/swift-pipeline/swift/LiveEvent.swift) · [native build](../../../fixtures/swift-pipeline/BUILD.bazel) | Portable values and errors, encoded references, equality/hash, kind rules, shared runtime, and live update delivery including pending wake and cancellation. This micro-fixture isolates the crossing contract. It does not duplicate the app-flow scenario. |
| [Supervisor creation and readiness](../../../examples/crates/e2e-support/live/run-supervised.py#L23-L329) · [profile and app monitoring](../../../examples/crates/e2e-support/live/run-supervised.py#L330-L471) · [cleanup and command modes](../../../examples/crates/e2e-support/live/run-supervised.py#L473-L761) | Owns process groups, child readiness, address substitution, deadlines, required fixture supervision, and identity record cleanup. The Bash ordinary-relay wrapper owns one process's config, scratch store and actual-bind pipe. These are separate lifetimes. Standalone and whole-app modes both call the same readiness and cleanup owner. [Bash wrapper](../../../examples/crates/e2e-support/live/run-local-relay.sh) · [Bazel runfiles](../../../examples/crates/e2e-support/live/BUILD.bazel) |
| [HTTP refusal](../../../examples/crates/e2e-support/live/run-failure-endpoint.py) · [close after receiving](../../../examples/crates/e2e-support/live/run-post-handshake-close.py) · [publication refusal or silence](../../../examples/crates/e2e-support/live/run-publication-relay.py) · [scripted read answers](../../../examples/crates/e2e-support/live/run-scripted-relay.py) | Distinct controlled faults show where a request or publication reached transport or protocol. The three WebSocket server scripts repeat the wire mechanics. HTTP refusal should stay a distinct case. The scripted read filter serves the fake server fixture, not the app's observation matcher. [Fixture contract](../../../examples/crates/e2e-support/live/README.md) |
| [Supervisor lifetime](../../../examples/crates/e2e-support/live/check-supervisor-lifetime.py) · [fixture wrapper lifetime](../../../examples/crates/e2e-support/live/check-fixture-lifetime.sh) · [standalone start/TTL](../../../examples/crates/e2e-support/live/check-ordinary-command.py) · [ordinary relay checks](../../../examples/crates/e2e-support/live/check-local-relay.sh) · [retained-identity inspection](../../../examples/crates/e2e-support/live/check-fixture-remnants.py) · [resistant process fixture](../../../examples/crates/e2e-support/live/resistant-process-tree.py) | Separate checks observe spawn/cleanup ordering, app cancellation, fixed or ephemeral binding, owned group cleanup when children resist, and leftover records. Retained-identity inspection is diagnostic rather than another process owner. |

## Verification and limits

The Rust implementation and test-driver ranges above reconcile to the inventory's callable
denominator. The 12 authored Swift files and all nine Python and three Bash fixture scripts were
checked by entry point or file. The review did not inspect generated Swift or the vendored relay's
whole source. The exact patch, Cargo workspace pin and declared executable are the repository
surface for that relay. [Pinned relay and proof boundary](../../../fixtures/nostr-rs-relay/README.md)

- A fresh scoped Bazel run at `c64ee034` passed all three test targets under
  `//examples/crates/e2e-support/...` and `//examples/crates/event-samples/...`. The ordinary
  fixture ran two tests and the event samples ran five unit tests and two doctests. The Swift
  configuration also built the benchmark native archive, both fixture native libraries, and
  `swift-fava-native`'s Bazel static library. Swift package execution is a separate step.
- The built delivery benchmark produced a mislabeled store row on the smallest one-event run.
  The cleanup witness reported `0` even while it held a real bound port. Their findings record
  the exact inputs and results. No new Swift runtime or release performance measurement was run.
