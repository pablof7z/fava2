# fava-routing

## Inputs, ownership and callers

- `fava-routing` combines ordered provider answers and maintains the selected destinations and filters for a route. `fava-live` owns change delivery. [Routing engine](../../crates/fava-routing/src/lib.rs#L321-L381) · [Live change cursor](../../crates/fava-live/src/lib.rs#L733-L784)
- `fava` installs providers. `fava-subscriptions` consumes routes for reads and `fava-publications` consumes them for delivery. Incremental answers must remain visible to both. [Read and publish behavior](../../docs/specs/routing.md#L675-L690) · [Resolved scope](../../docs/specs/routing.md#L692-L698)
- `fava-router-app` supplies configured picks, `fava-router-fallback` covers unmet demand, and `fava-router-outbox` discovers and caps per-key relay assignments. [App](../../crates/routers/app/src/lib.rs#L86-L122) · [Fallback](../../crates/routers/fallback/src/lib.rs#L74-L151) · [Outbox](../../crates/routers/outbox/src/lib.rs#L491-L679)

## Design issues

- [Two router crates implement the same relay list editing procedure](findings/routing/app-and-fallback-copy-the-same-relay-list-edits.md)
- [Routes maintain a second number for each visible change](findings/routing/route-revision-competes-with-live-change-count.md)
- [Opening a route scans an index used only during setup](findings/routing/installed-routing-keeps-an-unneeded-route-index.md)
- [Publication routing copies an event already held as an immutable snapshot](findings/routing/publication-route-copies-its-existing-snapshot.md)
- [The weak route handle has no current consumer](findings/routing/weak-route-handle-needs-a-current-job.md)
- [Route transitions guard against states the code cannot enter](findings/routing/route-states-no-live-caller-can-enter.md)
- [Router lookup runs the caller's clone code under the routing lock](findings/routing/router-lookup-clones-under-owner-lock.md)
- [A router's last answer can be lost while the route starts](findings/routing/router-close-can-hide-its-last-answer.md)
