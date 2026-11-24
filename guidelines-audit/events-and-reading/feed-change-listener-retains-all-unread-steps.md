# A slow feed reader keeps every unread change

**Documented trade-off.** The feed's ordered updates let a reader keep a copy of the list and apply
only its changed rows. Each reader has its own queue. While a reader remains alive and falls behind,
the queue keeps every transition and every event copy needed to apply it. The reader also keeps the
feed open. The separate current-list read serves callers that can render or compose directly from
what the feed already holds.
[Reader API](../../crates/fava-feed/src/lib.rs#L112)
[Queued changes](../../crates/fava-feed/src/lib.rs#L1895)
[Decision and different uses of the two reads](../../docs/specs/feed.md#L444)

For example, a screen could keep its reader while it is offscreen. If new notes keep arriving, the
queue grows for the entire time the reader is idle. The question is how much history
a slow reader actually needs. The queue's behavior is visible in code. No memory or app-lifetime
impact was measured.

**Advice.** Measure a paused reader through a realistic event burst. Keep exact ordered delivery
if callers require every step. If callers only need to catch up to the current list, discuss whether
they can start again from that list after a substantial delay. Avoid an arbitrary cap that silently
drops steps a caller needs. This serves principles I and IV.
