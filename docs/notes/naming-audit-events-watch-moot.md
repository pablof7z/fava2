# Events::watch/watch_with_options consolidation is moot

2026-10-16. Settles remove-or-consolidate item 10 of the naming audit.

At the audit's `0ab7cce` baseline, `fava-events` exposed `Events::watch` and
`Events::watch_with_options`, one delegating to the other with defaults, and the item's evidence
cited `event-samples/src/lib.rs:486` as a caller supplying those defaults explicitly.

Neither method exists in current `fava-events` (`grep -n "pub fn watch" crates/fava-events/src/
lib.rs` finds nothing); `Events`'s current read surface is `query`, `count` and `observe`. The cited
caller is also gone: `event-samples`'s `fetch_events()` was restored onto the current `fava::Fava`
facade and no longer references `fava-events` at all (it reads through `Fava::scoped(..)
.subscribe(..)`, not `Events` directly).

Whatever change consolidated `watch`/`watch_with_options` into `observe` happened as part of other,
unrelated work on `fava-events`, not this one; there is nothing left here to consolidate, and no
claim is made about when or why that happened.
