# A refused page can move the next request's starting point

**Confirmed behavior in source, unresolved retry contract.** `fava-feed` adds every readable
event it receives to the page's observation. On a refusal it also records the last event's
timestamp as the lane's oldest page answer, before checking whether that answer was EOSE or
`CLOSED`. The refused window is omitted from the `asked` record. The next request starts from
the oldest head or page timestamp, so a refusal after some events can move the starting point.
[Page frame collection](../../../../crates/fava-feed/src/lib.rs#L987-L1032) ·
[Page answer](../../../../crates/fava-feed/src/lib.rs#L1060-L1096) ·
[Oldest answer update](../../../../crates/fava-feed/src/lib.rs#L1423-L1451) ·
[Cursor calculation](../../../../crates/fava-feed/src/lib.rs#L747-L777)

If a relay starts at 100, sends a matching event at 90, then refuses the request, the next
page can start at 90. One paragraph promises the same page again. The next paragraph says
to start at the oldest event returned. The current test refuses before allowing the relay to
send the page and does not decide what partially returned history means.
[Two descriptions of refusal](../../../../docs/specs/feed.md#L283-L299) ·
[Existing refusal test](../../../../crates/fava-feed/src/tests.rs#L841-L881)

**Advice.** Settle whether only EOSE can move the boundary past an unfinished answer. If the
feed should retry the unfinished window, it can retain the received events while recording
the completed cursor separately. Keep both the decision and the window in `fava-feed`, and
keep `CLOSED` as a fact owned by the relay.
