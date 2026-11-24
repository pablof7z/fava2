# A feed can keep offering a boundary its next page cannot cross

**Reproduced through the public feed operations.** `fava-feed` chooses the newest cursor among ready heads. The
readiness calculation does not ask whether another page can be built there. The builder
includes the cursor second, and probes one second earlier when it would repeat the last
successful page. If the cursor is at the filter's lower time bound, that probe selects no
events. The builder returns without publishing an exhausted state, so the same lane remains
ready and continues to set the boundary.
[Cursor and readiness](../../../../crates/fava-feed/src/lib.rs#L747-L777) ·
[Status projection](../../../../crates/fava-feed/src/lib.rs#L853-L885) ·
[Page repeat and lower bound](../../../../crates/fava-feed/src/lib.rs#L917-L950) ·
[Selecting the boundary](../../../../crates/fava-feed/src/lib.rs#L1757-L1768)

For example, a lane at time 100 whose filter says `since: 100` can fill an inclusive page at
100 with events already in the list. The next probe would ask through 99 and is rejected
locally. If another lane can still page from 90, its work is skipped because it is below the
unchanged boundary.

This occurred in three runs using `MockTransport` and the Bazel-built libraries at `c64ee034`:

1. Put one event by the same author at time 100 on mock relay A. Put that author's events at
   90 and 80 on mock relay B. Open a feed with one pinned source per relay, both `limit: 1`,
   and `since: 100` on A only.
2. Wait until both relay rows report `Ready` and the boundary is 100. Call `load_older(1)`
   and wait until A reports one answered page and `Ready` again.
3. Call `load_older(1)` three more times. Count outgoing mock requests containing `until`.
   Across the whole run, the only page went to A. The boundary remained 100, and B's event
   at 80 stayed behind the unrequested page.

**Advice.** Keep the next-window rule in `fava-feed`. Have the same rule decide whether a lane
can set the boundary and whether it can ask the next page. When the source's lower bound makes
the next window impossible, move it out of the eligible set. Retain its already selected
events. Check at least two lanes with different lower bounds.
[Page window and repeat rules](../../../../docs/specs/feed.md#L272-L299)
