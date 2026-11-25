---
audit_concern: Lifetime and state
audit_crates: ["fava-scope", "fava"]
audit_subsystem: "Exclusive Relay Selection"
audit_violation: split-state
audit_summary: "Scopes that select the same exclusive relays can compare unequal because they still store unused extra relays."
audit_severity: Low
---

# A scope can retain a relay list it says it cleared

A lower-level caller can set exclusive relays, then add extra relays that cannot be used.
`fava-scope` still stores and compares the ignored list, making scopes with identical behavior
unequal. Store only the resolved selection. The ordinary `fava` builders already give exclusive
relays precedence.

[Human decision](../../docs/specs/scope.md#L792) ·
[Scope setters and equality](../../crates/fava-scope/src/lib.rs#L132) ·
[Builder resolution](../../crates/fava/src/lib.rs#L81)
