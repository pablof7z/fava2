---
audit_concern: Contract
audit_crates: ["fava-repl", "fava-publications"]
audit_subsystem: "Publication Display"
audit_violation: contract-mismatch
audit_summary: "An unsent publication can display a success mark in the REPL because accepted and answered totals are both zero."
audit_severity: Medium
---

# The terminal can show a success mark when no relay was asked

When a signed publication ends with no targets or answers, the REPL matches `accepted == answered`
and displays `✓ 0/0`. Show that no relay was asked. A success mark needs evidence of acceptance.
The branch is still present at `340c9c3b`.

[Terminal display rule](../../examples/fava-repl/modules/fava_publications/publication_card.rs#L235-L253) ·
[How the counts are computed](../../examples/fava-repl/modules/fava_publications/publication_card.rs#L43) ·
[Delivery end rule](../../crates/fava-publications/src/lib.rs#L161) ·
[No destination finding](../connections-and-delivery/publication-with-no-destination.md)
