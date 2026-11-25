---
audit_concern: Verification
audit_crates: ["fava-event-builder", "fava-relay", "fava-transport-mock", "fava-repl", "e2e-support"]
audit_subsystem: "Formatting and Lint Targets"
audit_violation: verification-gap
audit_summary: "The recorded format check failed on four targets and Clippy rejected a large Publishable variant."
audit_severity: Low
---

# The formatting and code checks are failing

At `8779e084`, format checks reported four files across relay, transport, terminal, and fixture
targets. Clippy failed on the same `Publishable` size warning in the `fava-event-builder`
library and test targets. Before changing its representation, check whether the extra allocation
would affect the ordinary send path.

[Formatting commands and scope](../../docs/testing.md#checks) ·
[Warning treated as a check failure](../../.bazelrc#L13) ·
[Publishable](../../crates/fava-event-builder/src/lib.rs#L337) ·
[Relay tests](../../crates/fava-relay/tests/relay.rs#L166) ·
[Transport mock](../../crates/fava-transport-mock/src/lib.rs#L316) ·
[Terminal command tests](../../examples/fava-repl/tests/commands.rs#L47) ·
[Relay fixture tests](../../examples/crates/e2e-support/tests/ordinary_checks.rs#L51)
