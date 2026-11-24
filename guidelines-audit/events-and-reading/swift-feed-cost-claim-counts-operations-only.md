# Swift feed notes overstate the savings from changed rows

**Documentation and measurement tension.** fava-feed computes where changes belong so Swift
can apply only those changes. The Swift helper describes the cost as independent of the total
number of rows. It uses array insertion and removal by position. A change near the top can move
many existing rows, even when only one changed row crossed from Rust.
[Swift row helper and cost claim](../../crates/fava-feed/swift/FeedRows.swift#L4)
[Swift applies edits by position](../../crates/fava-feed/swift/FeedRows.swift#L53)
[Rust change-list design](../../docs/specs/feed.md#L444)

For example, adding one new note at the top of a 5,000-note feed sends one new note into Swift.
The array still has to make room for it. Scrolling speed and the effect of a different collection
remain unmeasured.

**Advice.** Describe the verified saving as proportional to the number of rows crossing the
language boundary. Use the existing timing measurement to compare changes at different positions
and list sizes before changing the collection or adding machinery. This serves principles I and IV.
