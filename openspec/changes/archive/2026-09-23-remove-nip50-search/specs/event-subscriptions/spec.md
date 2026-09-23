## REMOVED Requirements

### Requirement: Search is answered by relays, not by subscriptions
**Reason**: `Relay::search()` is removed and there is no longer a relay search path to redirect to. `SubscribeError::Search` is also removed. Every Fava entry point that accepts a `nostr::Filter` SHALL strip `filter.search` (set it to `None`) before using the filter for matching, querying, counting, or wire encoding; no Fava operation gives the `search` field any semantics.
**Migration**: Remove any call site that handles `SubscribeError::Search`. A subscription whose filter carries `search` text now proceeds; `filter.search` is stripped before matching, so the text is silently ignored.
