# Native contract experiment

A bounded experiment in independent native implementations governed by shared contracts.

## Requested

> what if instead I grab a bunch of BDD scenarios that define all the outer layer and contracts of how a "fava" should work, and then I build a fava directly in swift, a fava directly in kotlin, and a fava directly in rust, etc, etc.

> So these wouldn't be bindings or anything, it would be native code that has the same architectural concepts and mechanics …

> … the specs would be the code, fava swift and fava kotlin would behave relatively similarly and only differ where a native approach is more idiomatic.

2026-11-11, Codex session `01a1cc37-4ddc-70a2-947f-43b1176405ba`; exact UTC message time
unavailable. An exploratory idea, not approval to replace the current Rust implementation or
Swift bindings.

> perform the experiment

2026-11-15, same Codex conversation; exact UTC message time unavailable. The user accepted an
experiment proposed by the agent: run fava-relay's request-sharing scenarios in one additional
native language, then carry one meaningful contract change through both implementations.

## Assumptions

- A1. Swift is the second language. The experiment implements fava-relay's request-sharing
  responsibility only; it is not a complete native Fava or a platform migration.
- A2. Both languages execute the same canonical
  `crates/fava-relay/tests/features/request_grouping.feature`. Rust exercises the existing
  fava-relay through its public API. Swift implements the behavior independently, without Rust
  bindings or a source translation.
- A3. The evolution extends the shared contract with an explicit opt-out from request sharing
  and independent request lifetimes for identical filters. This exercises fava-relay's existing
  `ReqOptions.groupable` capability; no new production semantics are adopted. The native
  implementation must gain the behavior if its baseline lacks it. Zero changes to an owner
  already satisfying the extended contract is a result to record.
- A4. Clock control, transport recording and scenario adapters belong to each language's runner.
  Request sharing and release belong to its implementation. Step definitions must not implement
  the behavior they assert.
- A5. Baseline results, the extended-contract failures and the successful adaptation are recorded
  separately. An unsupported scenario step is runner work, not evidence that the product's
  implementation violated the behavior.
- A6. Shared scenarios provide evidence only for the behaviors they express. They do not prove
  complete equivalence, complete architectural conformance, native mobile lifecycle integration,
  or the cost of maintaining entire native libraries.

## Design

The [existing fava-relay scenarios](../../crates/fava-relay/tests/features/request_grouping.feature)
are the shared executable contract. The three baseline scenarios cover pending author union,
final-holder release and separate filters containing limits. The evolution specifies that an
identical-filter request opting out of sharing retains its own wire request and release lifetime.

Each implementation owns request grouping, the debounce deadline, the wire request identity and
holder lifetime. Each runner maps the shared scenario's operations into native API calls and
observes REQ and CLOSE output. Rust can implement release through `Drop`; Swift can expose an
explicit release operation. The specified observable lifetime is shared.

The experiment uses controlled time and completed-work barriers when asserting the absence of
messages. It preserves the existing [ownership rules](boundaries.md) and
[verification scope](verification.md#correctness-checks-beyond-unit-tests). The independent Swift
slice has no event interpretation, observation membership, routing or publication responsibility.

The Swift package is in `spikes/native-relay-contract/swift`. The
[experiment report](../../spikes/native-relay-contract/README.md) records the executed evidence,
adaptation work and limits.
