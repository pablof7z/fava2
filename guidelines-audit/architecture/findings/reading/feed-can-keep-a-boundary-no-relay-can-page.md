---
audit_concern: Duplicated policy
audit_crates:
  - fava-feed
audit_subsystem: Subscriptions & Feeds
audit_violation: duplicated-policy
audit_summary: "A head with no valid next window can hold the paging boundary and block other relays."
audit_severity: High
---

# A feed can keep offering a boundary its next page cannot cross

`fava-feed` can keep a lane eligible when its next page would cross `since`. Its inclusive page at
time 100 succeeds; the next probe at 99 is rejected locally, leaving 100 as the boundary and
blocking an eligible lane at 90. Three `MockTransport` runs at `c64ee034` each sent only the first
page to A, leaving B's event at 80 unread. The lanes used `limit: 1`; A had `since: 100`.

Use the same next-window decision for eligibility and request creation. Drop exhausted lanes from
boundary selection while keeping their events.

[Cursor and readiness](../../../../crates/fava-feed/src/lib.rs#L747-L777) ·
[Status projection](../../../../crates/fava-feed/src/lib.rs#L853-L885) ·
[Page repeat and lower bound](../../../../crates/fava-feed/src/lib.rs#L917-L950) ·
[Selecting the boundary](../../../../crates/fava-feed/src/lib.rs#L1757-L1768) ·
[Page window and repeat rules](../../../../docs/specs/feed.md#L272-L299)
