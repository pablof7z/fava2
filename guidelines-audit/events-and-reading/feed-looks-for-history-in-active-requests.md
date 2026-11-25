---
audit_concern: Lifetime and state
audit_crates: ["fava-feed", "fava-subscriptions"]
audit_subsystem: "Paging Source Lifetime"
audit_violation: srp
audit_summary: "The feed uses active request lifetime to decide whether a relay remains available for older pages."
audit_severity: Medium
---

# A relay can finish and fall out of the feed

With `close_on_eose()`, a completed request leaves the active request list. `fava-feed` uses that
list for both relay rows and paging, so completion can remove the relay from the feed. If completed
heads should remain pageable, preserve the answer independently of whether the request is still
open.

[Feed's builder overrides](../../crates/fava-feed/src/lib.rs#L352) ·
[Active requests drive paging](../../crates/fava-feed/src/lib.rs#L732) ·
[Active requests drive relay rows](../../crates/fava-feed/src/lib.rs#L779) ·
[Request removal after completion](../../crates/fava-subscriptions/src/lib.rs#L303) ·
[User request for independent relay completion](../../docs/specs/subscriptions.md#L1055)
