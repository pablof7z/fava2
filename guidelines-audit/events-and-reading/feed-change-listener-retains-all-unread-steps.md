---
audit_concern: Lifetime and state
audit_crates: ["fava-feed"]
audit_subsystem: "Change Listener Backlog"
audit_violation: unbounded-retention
audit_summary: "An idle change listener retains the feed and every unread transition until it catches up or drops."
audit_severity: Medium
---

# A slow feed reader keeps every unread change

Each live change listener retains the feed and an unbounded queue of unread transitions. An
offscreen listener that stays alive can accumulate event copies. Measure a paused reader and
decide whether the reader needs every transition or can catch up from a snapshot. No memory
impact was measured.

[Reader API](../../crates/fava-feed/src/lib.rs#L112) ·
[Queued changes](../../crates/fava-feed/src/lib.rs#L1895) ·
[Decision and different uses of the two reads](../../docs/specs/feed.md#L444)
