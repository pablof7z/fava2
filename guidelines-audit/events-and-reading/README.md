# Events and reading

## Event interpretation and storage

- [Storage backends interpret deletion policy](deletion-rules-travel-with-the-raw-event.md)
- [Reading docs describe a duplicate path for publications](reading-documents-disagree-about-publications.md)
- [A widened view can retain a replaced event](observations-can-keep-an-old-version-after-widening.md)
- [Backends disagree on equal timestamps](cache-backends-disagree-about-equal-times.md)
- [Lookup for one address loads other addresses](version-lookup-reads-a-wider-set.md)
- [Cache failures leave no status](cache-failures-are-invisible.md)

## Filters, subscriptions, and feeds

- [The feed copies every filter field](feed-copies-every-filter-field.md)
- [Replacing page reads can drop matching events](feed-rebuilds-what-an-existing-page-knows.md)
- [Subscription callbacks can use different threads](subscription-callbacks-can-run-on-different-threads.md)
- [A finished request can drop a relay from the feed](feed-looks-for-history-in-active-requests.md)
- [Multiple filters can stop a relay from paging](paging-drops-relays-that-get-several-filters.md)
- [A slow reader retains all feed transitions](feed-change-listener-retains-all-unread-steps.md)
- [Swift changed rows can still move the whole array](swift-feed-cost-claim-counts-operations-only.md)
- [Feed paging timed out in a full test run](feed-paging-proof-depends-on-timing.md)
