# Native Fava contract experiment

An independent native Swift request-sharing implementation and the actual Rust `fava-relay`
execute the same [Gherkin feature](../../crates/fava-relay/tests/features/request_grouping.feature).
The starting repository revision is `2962f603`. This experiment is a slice of one owner, not a
native implementation of all Fava.

## Shared contract and native mechanics

The feature specifies three behaviors: compatible pending author filters aggregate within a
5 ms window; releasing one request preserves the shared relay subscription until its final
holder releases; distinct author filters with a limit stay separate. The feature file is read
directly by both runners, without copying or translating its scenarios.

Swift's `RelayRequests` actor owns grouping, subscription identity, holders, the first-request
deadline, and request-before-close write ordering. It has no account, observation, routing,
signing or storage logic. Its filter subset supports kinds, authors and an optional limit;
it does not implement all Nostr filter fields or `fava-relay` behavior.

The Swift runner translates steps into native operations and asserts emitted messages. Its
manual clock resumes the owner's timer; `settle()` awaits completion of due owner work before
assertions. It uses no wall-clock sleeps. Request release is an awaited `Request.cancel()`;
it does not rely on Swift deinitialization timing. Rust's existing runner releases `Req` through
`Drop` and uses paused Tokio time plus a completed-write barrier.

The Swift transport records typed `REQ` and `CLOSE` messages. This exercises request-sharing
decisions against a fake connected transport, not WebSocket I/O, JSON encoding, real-time
scheduling, reconnects, EOSE, authentication, full filters or application observation delivery.
The actor is native Swift code with no Rust dependency or binding.

## Baseline result

On 2026-11-15, Swift 6.4.2 on arm64 macOS built the package and passed **3 scenarios / 25 steps**.
The Rust runner passed the same **3 scenarios / 25 steps** against the actual `fava-relay` owner.
The native Swift owner is 150 lines; the runner, manual clock and recording transport are
215 lines. These are implementation sizes, not a measure of economic savings.

From the repository root:

```sh
xcodebuildmcp swift-package build --package-path "$PWD/spikes/native-relay-contract/swift"
spikes/native-relay-contract/swift/.build/debug/relay-scenarios crates/fava-relay/tests/features/request_grouping.feature
tools/bazelw test //crates/fava-relay:bdd --test_output=all --nocache_test_results
```

The Swift executable requires a feature path. It reports each scenario and exits nonzero for
failed assertions, unknown steps, unsupported Gherkin syntax or an empty feature. The parser
supports only the concrete Gherkin subset present in this contract; it is not a general Gherkin
implementation.

## What the baseline establishes

The three existing scenarios can serve as one shared executable contract for two native
implementations, with different concurrency and lifecycle mechanisms. The Swift owner contains
the behavior; step definitions do not aggregate filters or decide when subscriptions close.

The feature alone leaves some details unspecified. The additional owner rules came from
[fava-relay's specification](../../docs/specs/relays.md), especially A6–A9: the first pending
request sets the deadline, later arrivals do not extend it, sent filters keep their identity,
and pending work with no holders produces no wire request. The feature does not itself exercise
every one of those rules. Passing it is bounded evidence, not proof of full equivalence.

This is not a clean-room comparison: the Swift implementer read the Rust test bindings before
the ownership split was refined, but did not read Rust's production request-sharing code.
The native owner was written from the feature and the shared ownership/behavior documents.
