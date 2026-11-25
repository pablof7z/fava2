---
audit_concern: Lifetime and state
audit_crates: ["fava-feed", "fava-observations"]
audit_subsystem: "Subscriptions & Feeds"
audit_violation: too-complex
audit_summary: "Rebuilding an observation on refilter can discard still-matching events or recover obsolete versions."
audit_severity: Medium
---

# A feed rebuilds pages when their filters change

On refilter, `fava-feed` replaces an observation and adds exact-ID filters to recover its rows.
The replacement can include older versions or drop still-matching rows when `skip_cache()` is
set. `fava-observations` already supports updating an existing observation. Use that operation
if it preserves the page’s relay and time range.

[Feed reconstruction](../../crates/fava-feed/src/lib.rs#L387) ·
[Replacing a page](../../crates/fava-feed/src/lib.rs#L1151) ·
[Observation filter change](../../crates/fava-observations/src/lib.rs#L255) ·
[Feed decision and skip-cache limitation](../../docs/specs/feed.md#L379)
