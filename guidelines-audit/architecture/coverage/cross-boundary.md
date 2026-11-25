# Cross-crate ownership

## New findings

- [Fallback and outbox repeat filter narrowing](../findings/cross-boundary/two-routers-decide-when-to-narrow-a-filter.md).
- [Both event-store backends maintain the same count contract test](../findings/cross-boundary/store-contract-checks-repeat-between-backends.md).

## Shared decisions

- The cache, memory backend, SQLite, and profile reads disagree or duplicate the time-and-ID ordering rule. [Shared comparator](../../../crates/fava-event-model/src/lib.rs#L107-L123) · [Cache disagreement](../../events-and-reading/cache-backends-disagree-about-equal-times.md) · [Profile disagreement](../../primitives-and-protocols/profile-chooses-its-own-newest-event.md)
- The cache and observations repeat the relay-admission rule. Observations own membership over time. Physical backends own their execution plans. [Relay admission](../findings/storage/stored-and-live-reads-repeat-relay-admission.md) · [Observation matching](../findings/reading/observation-matches-cache-confirmed-events-again.md)
- Providers choose destinations, `fava-routing` merges picks, `fava-subscriptions` tracks demand, and `fava-relay` decides whether requests can share a wire operation. [Recent answer eligibility](../../../crates/fava-subscriptions/src/lib.rs#L107-L146) · [Wire coverage](../../../crates/fava-relay/src/cover.rs#L113-L135)
- `fava-primitives` can parse shared public-key tags. Group roles, first-peer selection, and unique recipients remain part of their respective callers' policy. [Shared parser](../../../crates/fava-primitives/src/mapping.rs#L26-L38) · [Group duplicate](../findings/protocols/group-member-reads-repeat-public-key-parsing.md) · [Other parser copies](../../connections-and-delivery/public-key-tag-parsing.md)
- A relay, publication, or session owner decides when its own state changes. Each can defer notification until it releases its lock through `fava-live`. [Deferred notification](../../../crates/fava-live/src/lib.rs#L413-L452) · [Relay locks](../findings/relay/relay-state-wakes-readers-while-holding-state-locks.md) · [Publication callback](../findings/publication/publication-callback-can-block-its-own-reader.md) · [Session transition](../findings/assembly/session-transition-wakes-mid-update.md)

## Independent reproduction

The router's [lost update](../findings/routing/router-close-can-hide-its-last-answer.md), SQLite [split limit](../findings/storage/sqlite-filter-splitting-multiplies-the-limit.md), [blocked feed paging](../findings/reading/feed-can-keep-a-boundary-no-relay-can-page.md), [publication repeat saves](../findings/publication/unchanged-publications-are-saved-again.md), [callback stall](../findings/publication/publication-callback-can-block-its-own-reader.md), [changed relay URL](../findings/foundations/relay-url-text-changes-its-address.md), [eager live read](../findings/foundations/collecting-live-views-computes-an-unread-input.md), and [unchanged private edit](../findings/protocols/unchanged-private-list-is-reencrypted.md) reproduced in local exercises. Deployed behavior and performance remain unverified.
