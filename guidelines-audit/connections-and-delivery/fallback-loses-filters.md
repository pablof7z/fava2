---
audit_concern: Contract
audit_crates: ["fava-router-fallback", "fava-routing"]
audit_subsystem: "Fallback Filter Coverage"
audit_violation: contract-mismatch
audit_summary: "Fallback can drop a filter when an earlier router covers the same author for a different filter."
audit_severity: High
---

# Fallback routing can lose a whole filter

A custom router can route Alice’s notes and report Alice covered. `fava-router-fallback` then
treats Alice as covered across the entire read and skips the separate reactions filter. Fallback
should credit the work each earlier destination actually carries. The existing examples cover
partial author coverage and authorless filters individually.

[Router contract](../../crates/fava-routing/src/lib.rs#L77) ·
[Fallback decision](../../crates/routers/fallback/src/lib.rs#L86) ·
[Fallback examples](../../crates/routers/fallback/src/tests.rs#L88) ·
[Routing design](../../docs/specs/routing.md#L1113)
