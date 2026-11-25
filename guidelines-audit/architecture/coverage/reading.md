# Event observations, relay demand, and feeds

## Findings from this pass

- [One observation edit forgets matching work for every relay scope](../findings/reading/observation-edit-erases-all-matching-work.md)
- [Closing an observation can mark an undelivered filter change as ready](../findings/reading/observation-can-mark-undelivered-filters-ready.md)
- [Observation backfill repeats the cache's filter decision](../findings/reading/observation-matches-cache-confirmed-events-again.md)
- [Mapped observations compute event counts and times in two places](../findings/reading/mapped-values-compute-the-same-counts-two-ways.md)
- [A subscription can combine new filters with an old route](../findings/reading/subscription-can-mix-a-route-with-new-filters.md)
- [An unchanged subscription demand still wakes feed readers](../findings/reading/unchanged-demand-still-reenters-relay.md)
- [The feed checks for an active page separately from reserving one](../findings/reading/feed-can-start-overlapping-pages.md)
- [A feed can use a previous connection's last event for a new answer](../findings/reading/feed-reuses-head-answer-for-a-new-request.md)
- [A feed can keep offering a boundary its next page cannot cross](../findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md)
- [A refused page can move the next request's starting point](../findings/reading/feed-cursor-can-use-partial-refused-page.md)
- [The feed publishes a boundary from a separate read of the same paging state](../findings/reading/feed-boundary-is-published-from-a-separate-scan.md)
- [Merging feed sources can replace a signed event with an unsigned copy](../findings/reading/feed-can-replace-a-signed-event-with-an-unsigned-copy.md)

## Ownership

- `fava-observations` owns which events a live observation holds and how its membership changes. Cache admission is a shared question. [Selection state](../../../crates/fava-observations/src/selection.rs#L18-L32) · [Shared predicate](../findings/storage/stored-and-live-reads-repeat-relay-admission.md)
- `fava-subscriptions` resolves logical demand from scope, routing, and freshness. `fava-relay` owns sharing actual wire requests. [Demand refresh](../../../crates/fava-subscriptions/src/lib.rs#L629-L752) · [Wire planner](../../../crates/fava-relay/src/requests.rs#L245-L295)
- `fava-feed` owns the combined display, membership by source and page, and pagination. The event cache owns stored event state and does not supply request cursors. [Feed membership](../../../crates/fava-feed/src/lib.rs#L1779-L1827) · [Event changes](../../../crates/fava-events/src/lib.rs#L158-L176)
- Earlier findings cover [older versions after widening](../../events-and-reading/observations-can-keep-an-old-version-after-widening.md), [dropped paging history](../../events-and-reading/feed-looks-for-history-in-active-requests.md), [multi-filter paging](../../events-and-reading/paging-drops-relays-that-get-several-filters.md), [duplicated filter conversion](../../events-and-reading/feed-copies-every-filter-field.md), and [retained listener changes](../../events-and-reading/feed-change-listener-retains-all-unread-steps.md).

## Verification and remaining questions

Scoped Bazel and Swift-enabled Rust tests passed. The workspace-run feed failures remain unexplained. A separate mock relay exercise reproduced the [stuck paging boundary](../findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md). The other interleavings and device cost remain open.
