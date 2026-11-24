# The formatting and code checks are failing

At `8779e084`, the documented formatting check failed on four Bazel targets. It reported four
distinct files: tests in `fava-relay`, source in `fava-transport-mock`, terminal command tests,
and relay fixture tests. The code check failed on the `fava-event-builder` library and tests for
the same warning: the two alternatives in `Publishable` have very different sizes. Neither
result by itself establishes a product behavior defect.
[Formatting commands and scope](../../docs/testing.md#checks)
[Warning treated as a check failure](../../.bazelrc#L13)
[Publishable](../../crates/fava-event-builder/src/lib.rs#L337)
[Relay tests](../../crates/fava-relay/tests/relay.rs#L166)
[Transport mock](../../crates/fava-transport-mock/src/lib.rs#L316)
[Terminal command tests](../../examples/fava-repl/tests/commands.rs#L47)
[Relay fixture tests](../../examples/crates/e2e-support/tests/ordinary_checks.rs#L51)

**Advice.** Restore formatting on the named files and assess how the two publication inputs are
stored on the normal send path. Changing their layout can add memory allocation, so choose deliberately before
applying the tool's suggestion. The project allows a failing check while work lands. Keep that
status visible and reserve “verified” for checks that passed. This follows principle IV and the
constitution's review rules. [Repository landing rule](../../AGENTS.md#L79)
