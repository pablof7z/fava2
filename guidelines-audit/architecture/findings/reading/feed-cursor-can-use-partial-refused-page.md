---
audit_concern: Lifetime and state
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: split-state
audit_summary: "A refused page can advance the next request cursor without completing its window."
audit_severity: Medium
---

# A refused page can move the next request's starting point

`fava-feed` can record a page's final received timestamp before distinguishing `EOSE` from `CLOSED`.
A page starting at 100 that sends an event at 90 and then refuses can move the next start to 90
without being recorded as completed. The spec gives conflicting retry guidance. Its test refuses
before sending events.

Decide whether only `EOSE` advances the cursor. If unfinished windows are retried, retain received
events separately from the completed cursor.

[Page frame collection](../../../../crates/fava-feed/src/lib.rs#L987-L1032) ·
[Page answer](../../../../crates/fava-feed/src/lib.rs#L1060-L1096) ·
[Oldest answer update](../../../../crates/fava-feed/src/lib.rs#L1423-L1451) ·
[Cursor calculation](../../../../crates/fava-feed/src/lib.rs#L747-L777) ·
[Two descriptions of refusal](../../../../docs/specs/feed.md#L283-L299) ·
[Existing refusal test](../../../../crates/fava-feed/src/tests.rs#L841-L881)
