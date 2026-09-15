## MODIFIED Requirements

### Requirement: Filters support every NIP-01 field
A query SHALL return the stored events that nostr's `Filter::match_event` matches with any of its filters, each once, in nostr's `Event` order: newest `created_at` first, then lowest id. So:
- `ids`, `authors`, `kinds` and each single-letter tag condition each match any of their values;
- the tag conditions of different letters all have to match, and letters are case-sensitive;
- `since` and `until` bound `created_at` inclusively.

The `search` bullet is removed. Fava strips `filter.search` to `None` at every entry point that accepts a `nostr::Filter` (subscription matching, `Events::watch`, `Events::query`, `Events::count`, and relay REQ wire encoding), so no query or count issued through Fava ever carries a non-`None` `search` value.

A filter's `limit` SHALL keep that filter's first matching events in that order and count distinct events. A count SHALL give the number of distinct matching events, ignoring `limit`.

#### Scenario: Two tag letters
- **WHEN** a filter asks for `#e` X and `#p` Bob
- **THEN** it returns events tagging both, and not events tagging only one

#### Scenario: An event matching two tag values
- **WHEN** a filter asks for `#t` `x` or `y` with `limit` 2, the newest event carries both, and an older one carries `x`
- **THEN** the query returns both events

#### Scenario: Limits apply per filter
- **WHEN** a query has two filters, kind 1 with `limit` 1 and kind 7 with `limit` 1
- **THEN** it returns the newest kind-1 and the newest kind-7 event

#### Scenario: An empty author set
- **WHEN** a filter's `authors` is an empty set
- **THEN** it constrains nothing, as `Filter::match_event` treats it
