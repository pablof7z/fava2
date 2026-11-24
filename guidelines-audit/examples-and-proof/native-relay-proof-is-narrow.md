# The two-language relay experiment checks one small part

The Rust library and an independent Swift implementation pass the same four scenarios about
sharing relay requests. The expanded example caught missing Swift behavior. The Rust production
code already supported that behavior, so the experiment measured new Swift behavior and test
adaptation in both languages. It did not measure the cost of making the same production change
twice. The Swift runner also records messages in memory. It does not open a connection to a relay,
read events, reconnect or handle authentication.
[Experiment results and scope](../../spikes/native-relay-contract/README.md#findings-and-limits)
[Four shared scenarios](../../crates/fava-relay/tests/features/request_grouping.feature)
[What the user authorized](../../docs/specs/native-contract-experiment.md#requested)

The scenarios share text but each runner still interprets it. For example, Swift configures a
five-millisecond window in its connection step. The step that says the window is five milliseconds
then checks only that no request is pending in the recorded output. This is fine for the four
fixed examples, but changes to how timing is described can require work in both runners before
any library behavior is checked.
[Swift runner's setup and step definitions](../../spikes/native-relay-contract/swift/Sources/RelayScenarios/Runner.swift#L118)

**Advice.** Keep the result as evidence for shared examples and leave production language choices
with the user. If maintenance cost must inform that choice, pick one new behavior that both
implementations lack and record changes to the library, the runner and the stated behavior
separately. This follows principles I and IV.
