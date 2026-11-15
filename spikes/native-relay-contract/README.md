# Native Fava contract experiment

An independent native Swift request-sharing implementation and the actual Rust `fava-relay`
execute the same [Gherkin feature](../../crates/fava-relay/tests/features/request_grouping.feature).
The starting repository revision is `2962f603`. This experiment is a slice of one owner, not a
native implementation of all Fava.

Both implementations pass the final **4 scenarios / 35 steps**. Adding a scenario for opting out
of sharing exposed a real Swift behavior gap, then passed after a small owner change. Rust
already implemented that behavior and needed only scenario bindings. No Rust production semantics
were changed.

## Shared contract and native mechanics

The baseline feature specifies three behaviors: compatible pending author filters aggregate within a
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

The baseline is preserved in commit `8ccd9c5a`. To reproduce its three-scenario result, create a
separate worktree at that commit and run the same commands below from its root; both the Swift
implementation and the canonical feature at that revision are the baseline. The current revision
runs the four-scenario result.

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

## Contract evolution

The fourth scenario adds an independently held request with the same filter but explicitly
opts it out of sharing. Both requests are pending in the same debounce window, so an
implementation that ignores the option shares them and fails. After release of the first
request, exactly one relay subscription closes and one remains; after release of the other,
each subscription has closed exactly once. Assertions use the unordered pair of wire IDs,
without assigning consumers to incidental ID allocation order.

This is a shared-scenario expansion of an existing `fava-relay` rule (A47), not a new production
requirement. It exercises evolution with implementations at different levels of completeness:
Swift needed new owner behavior; `fava-relay` already had `ReqOptions.groupable = false`.

The controlled sequence on 2026-11-15 was:

1. Run both baseline implementations: **3 scenarios / 25 steps passed**.
2. Add the canonical scenario. Rust failed on an undefined non-groupable step after 28 passed
   steps. This was missing runner coverage, not a Rust owner failure.
3. Bind every new Swift step and accept the `groupable` argument while leaving its behavior
   ignored. The build succeeded; the runner exited 1 with this behavioral failure:

   ```text
   PASS Pending requests aggregate their authors
   PASS A shared subscription stays open until its final request is released
   PASS Different author filters containing limits do not aggregate
   FAIL A request opting out of sharing keeps an independent lifetime: expected two independent REQs; got 1
   3/4 scenarios passed; 29 steps passed
   ERROR 1 scenario(s) failed
   ```

4. Store the option on native Swift subscriptions and admit sharing only when both requests
   allow it. The same feature then passed **4 scenarios / 35 steps**, exit 0.
5. Bind Rust's new steps to its existing public `groupable` option and inspect independent
   subscription lifetimes. The actual `fava-relay` passed **4 scenarios / 35 steps**.

The final Swift output from the command above was:

```text
PASS Pending requests aggregate their authors
PASS A shared subscription stays open until its final request is released
PASS Different author filters containing limits do not aggregate
PASS A request opting out of sharing keeps an independent lifetime
4/4 scenarios passed; 35 steps passed
```

Relative to the baseline commit, Swift's owner changed by 5 added and 3 removed lines, including
the new argument; the runner changed by 31 added and 2 removed lines. The final owner is
152 lines and the runner/fixtures are 244 lines. The Rust runner changed by 73 added and
9 removed lines; Rust's production owner changed by zero lines. These sizes include native
adaptation and assertions and should not be read as comparative implementation effort.

## Findings and limits

The existing scenarios can serve as one shared executable contract for two native
implementations, with different concurrency and lifecycle mechanisms. The Swift owner contains
the behavior; step definitions do not aggregate filters or decide when subscriptions close.

The evolution demonstrates that the shared scenario can detect an implementation that accepts
the same option but gives it the wrong meaning. It also shows the continuing per-language work:
both runners needed bindings, and Swift needed its own behavior change. The native runner and
fixtures are larger than this small owner, so shared scenarios do not remove adaptation cost.

This experiment does not establish total maintenance cost, performance equivalence, arbitrary
regeneration from specs, full architectural conformance, or that replacing the Rust core is the
right product decision. A real requirement new to both owners was not measured; Rust's zero-line
owner change should remain visible in any comparison.

The feature alone leaves some details unspecified. The additional owner rules came from
[fava-relay's specification](../../docs/specs/relays.md), especially A6–A9: the first pending
request sets the deadline, later arrivals do not extend it, sent filters keep their identity,
and pending work with no holders produces no wire request. The feature does not itself exercise
every one of those rules. Passing it is bounded evidence, not proof of full equivalence.

This is not a clean-room comparison: the Swift implementer read the Rust test bindings before
the ownership split was refined, but did not read Rust's production request-sharing code.
The native owner was written from the feature and the shared ownership/behavior documents.
