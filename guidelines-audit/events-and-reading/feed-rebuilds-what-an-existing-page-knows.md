# A feed rebuilds pages when their filters change

**Source-confirmed tension.** To keep events that still match after a filter changes, fava-feed
starts a replacement observation and opens extra filters that name IDs of previously shown events.
It then stops the old observation. fava-observations already retains matching events when an
existing observation's filter changes. The feed's extra ID filters can ask for exact older versions,
which has a different meaning from keeping an item in a normal current-version read. With
`skip_cache()`, the newly opened observation starts empty and the page can lose items that still
match. The feed specification records that limitation in the decision to reconstruct the page.
[Feed reconstruction](../../crates/fava-feed/src/lib.rs#L387)
[Replacing a page](../../crates/fava-feed/src/lib.rs#L1151)
[Observation filter change](../../crates/fava-observations/src/lib.rs#L255)
[Feed decision and skip-cache limitation](../../docs/specs/feed.md#L379)

For example, an app has loaded a page of notes from two people using a feed that skips stored data.
The user stops following one of them. The notes from the other person still match, but the old
observation holding them is gone. The replacement performs no stored read and starts with none of
those notes. The feed deliberately preserves its progress through the older history, so the app
cannot rely on revisiting that page to recover them.

**Advice.** Check whether a page can update the filter on the observation it already owns, using
the same operation other subscriptions use. Preserve its existing older time range and relay choice.
Confirm how a page should react when the source adds unrelated new filters before adding a more
general view operation. This serves principles II, III and IV.
