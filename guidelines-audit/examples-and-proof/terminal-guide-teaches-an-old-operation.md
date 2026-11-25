---
audit_concern: Documentation
audit_crates: ["fava-repl"]
audit_subsystem: "Publication Example"
audit_violation: documentation-drift
audit_summary: "The terminal guide calls the removed scoped method and stops before reaching a relay."
audit_severity: Low
---

# The main terminal example uses a removed operation

At `8779e084` the documented session stopped at `Fava.scoped` before reaching a relay. The
sample still calls it at `340c9c3b`. The runnable account example selects the signer and relay
through the ordinary publication builder. Link to that session.

[Session in the spec](../../docs/specs/e2e-apps.md#L3551) ·
[Supported publication operation](../../examples/fava-repl/modules/fava/mod.rs#L598) ·
[Runnable account publication demonstration](../../examples/fava-repl/showcase/account-publish/account-publish.fava)
