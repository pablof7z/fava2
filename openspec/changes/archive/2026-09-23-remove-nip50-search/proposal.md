## Why

NIP-50 relay search (`Relay::search`) is an optional relay capability. It requires Fava to track per-event search provenance (`SearchProvenance`, `Delivery.searches`, `EventRecord.searches`) through the entire ingest pipeline and persist that provenance in a dedicated SQLite table. This tracking exists solely to associate relay-ranked results with their originating search query — work that no other part of the system builds on and that is not required for a correct Nostr client. Removing it simplifies the public API surface, eliminates the provenance tracking path, and removes storage overhead without affecting any event-cache, subscription, or routing behavior.

## What Changes

- **BREAKING** Remove `Relay::search()` and its `Search` return type from `fava-relay`. No Fava API will forward a NIP-50 search text to a relay.
- **BREAKING** Remove `SearchProvenance` from `fava-event-model`. No type will pair a relay URL with a search text for provenance tracking.
- **BREAKING** Remove `Delivery.searches: BTreeSet<SearchProvenance>` and `EventRecord.searches: Arc<BTreeSet<SearchProvenance>>` and all constructors/accessors that carry or expose them.
- **BREAKING** Remove `Events::search()` from `fava-events`. Remove `SearchShared`, `SearchRegistry`, and the search-matching branch of event acceptance.
- **BREAKING** Remove `EventStore::query_search()` from `fava-event-store`.
- Remove the `searches` SQLite table, `save_searches()`, `query_search()` (SQLite), and the `searches` branch of `read_metadata()` from `fava-event-store-sqlite`.
- Remove `SubscribeError::Search`. Subscriptions whose filters carry a `search` text now proceed to local `Filter::match_event` matching rather than being refused. No relay search exists to redirect to.
- Remove `fava-events/tests/search.rs` and the search-rejection test in `fava-subscriptions`.
- Update `docs/architecture/subscriptions.md` to remove the NIP-50 search section.
- Reconcile `separate-relay-event-ownership`, `scoped-operations`, `relay-state-without-demand`, and `event-ingest-matching` to remove all search-provenance references before those changes are applied.

Preserved distinctions:
- `nostr::Filter.search` is an upstream-crate field and cannot be removed from the `Filter` type. It remains available and continues to apply as a local content match via `Filter::match_event` in event-cache queries and subscription matching.
- The REQ combining rule in `relay-access` currently excludes filters with `search` from subset merging. Since Fava no longer originates REQs with `search`, the exclusion is removed; the simpler rule covers all Fava-originated filters.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `relay-access`: Remove the NIP-50 search requirement and its scenario; remove `search` from the REQ pending-combination and subset-coverage exclusion rules.
- `event-subscriptions`: Remove the requirement refusing subscriptions that carry NIP-50 search text (and `SubscribeError::Search`); subscriptions with `filter.search` now reach local matching.

## Impact

- Public API breaks across `fava-relay`, `fava-event-model`, `fava-event-store`, `fava-event-store-sqlite`, `fava-events`, and `fava-subscriptions`.
- Callers of `Relay::search` and `Events::search` must be removed or replaced.
- SQLite databases opened after this change will lack the `searches` table; the store will refuse files written with it unless a migration is provided (none is; opening old files with the new code is a schema mismatch).
- Tests, benchmarks, examples, and documentation that exercise search provenance require removal or migration.
- Four active OpenSpec changes must be reconciled before application: `separate-relay-event-ownership` (search texts in batch acceptance and store save), `scoped-operations` (relay-access delta retains `search` in REQ combining rule), `relay-state-without-demand` (relay-access delta lists `search` as a demand operation), and `event-ingest-matching` (`SubscribeError::Search` listed as unchanged).
