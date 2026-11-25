---
audit_concern: Contract
audit_crates: ["fava-subscriptions", "fava-relay"]
audit_subsystem: "Recent Relay Checks"
audit_violation: contract-mismatch
audit_summary: "A relay's truncated author request can be remembered as a recent check for every requested author."
audit_severity: High
---

# A partial relay answer can be remembered as complete

Some relays cap the number of authors in a filter and still end the request normally.
`fava-subscriptions` records a recent check for every requested author, so a later read that
accepts recent results can skip authors the relay never checked. The already chosen fix belongs
in `fava-relay`, which can split one logical request transparently.

[Known gap and user decision](../../docs/specs/relays.md#L1024) ·
[Subscription checks](../../crates/fava-subscriptions/src/lib.rs#L437) ·
[Request planning](../../crates/fava-relay/src/relay.rs#L628)
