# Events and reading

This part of the audit follows an event from the point where fava-events accepts it, through
storage and matching, to an app's live view. It also follows fava-feed as it asks relays, the
servers that send Nostr events, for older pages. The audit inspected the event model, the shared
cache and both storage backends, observation and subscription handling, the feed, and their active
specifications at `8779e084`. The findings use source inspection unless they explicitly report a
test result. [Constitution](../../.specify/memory/constitution.md)

A case from this area is a good first fix when the visible behavior is clear and the existing
owner can correct it. Start by proving that a widened reading view stops showing a replaced
version. Separately, make the timing-sensitive paging test follow a controlled relay answer. The
feed changes that require a decision about expected behavior can follow.

## What an app reads

- [A wider observation can keep an old version](observations-can-keep-an-old-version-after-widening.md)
- [Storage choice can change which same-time events appear](cache-backends-disagree-about-equal-times.md)
- [Cache failures leave no record](cache-failures-are-invisible.md)
- [Subscription callbacks can run on different threads](subscription-callbacks-can-run-on-different-threads.md)

## Older pages and feed updates

- [A relay can finish and fall out of the feed](feed-looks-for-history-in-active-requests.md)
- [A feed rebuilds pages when their filters change](feed-rebuilds-what-an-existing-page-knows.md)
- [A second filter can stop a relay from paging](paging-drops-relays-that-get-several-filters.md)
- [The feed must copy every field of a library filter](feed-copies-every-filter-field.md)
- [A slow feed reader keeps every unread change](feed-change-listener-retains-all-unread-steps.md)
- [Swift feed notes overstate the savings from changed rows](swift-feed-cost-claim-counts-operations-only.md)
- [Feed paging proof depends on timing](feed-paging-proof-depends-on-timing.md)

## Ownership and evidence

- [Storage interprets a deletion again](deletion-rules-travel-with-the-raw-event.md)
- [A lookup for one event address loads other addresses](version-lookup-reads-a-wider-set.md)
- [Reading documents describe two sources of pending publications](reading-documents-disagree-about-publications.md)

The user agreed that a stored read could return fewer items than requested without promising the
relay or cache had run out. The user also deferred choosing a different current version for each
relay. Those decisions still apply to this audit. [Stored-read limits](../../docs/specs/event-store.md#L845)
[Deferred relay-specific versions](../../docs/specs/event-store.md#L870)
