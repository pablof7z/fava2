## RENAMED Requirements

- FROM: `### Requirement: Filter set fields and extra relays can be live`
- TO: `### Requirement: Filter set fields can be live`

## MODIFIED Requirements

### Requirement: Filter set fields can be live
A subscription's filters SHALL accept live sets for `ids`, `authors`, `kinds`, and single-letter tags. When a live set changes, the subscription SHALL yield the matches that the new values add and the removal of matches that removed values drop, and SHALL ask relays for added values. A live set that is empty SHALL match nothing and open no REQ.

Relay selection SHALL come from the subscription's scoped network policy rather than from fields on `Request`. `Request::from`, `Request::only_from`, and `Where` SHALL be removed.

#### Scenario: Following Dave
- **WHEN** a subscription to kind-7 reactions takes its authors from the live set of people Alice follows, and Alice follows Dave
- **THEN** the subscription yields Dave's cached reactions and asks Dave's relays for his reactions

#### Scenario: Unfollowing Eve
- **WHEN** Alice unfollows Eve
- **THEN** the subscription yields the removal of each of Eve's reactions

#### Scenario: Reading only from group hosts
- **WHEN** a subscription uses a live `only(hosts)` scope and host H is added
- **THEN** H is asked, no router is consulted, and no other relay is asked on behalf of that subscription

#### Scenario: Nothing liked yet
- **WHEN** a subscription's `ids` come from a live set that is empty
- **THEN** it matches nothing and no relay is asked

## ADDED Requirements

### Requirement: Scoped policy is a live subscription input
A subscription SHALL retain the live resolved policy supplied by `FavaHandle`. When that policy changes, the subscription SHALL reconcile its watch opening, cache participation, routing, relay work, authentication account, and visibility. New relay work SHALL open before obsolete work closes when required to avoid an avoidable gap, and held results SHALL be diffed against the new visibility and cache provenance.

#### Scenario: Routed subscription becomes explicit
- **WHEN** a live subscription changes from routed acquisition to `via([r])`
- **THEN** it opens the required work on R and stops its obsolete routed work
- **AND** future route changes do not add relays to that subscription

#### Scenario: Relays turn off
- **WHEN** a live subscription changes to `no_relays()`
- **THEN** it closes its relay and discovery work
- **AND** it remains able to receive admitted events accepted by other scopes

#### Scenario: Visibility narrows
- **WHEN** a live subscription changes from unrestricted visibility to `only([r])`
- **THEN** it removes held events known only from other relay sources
- **AND** retains matching events from R or `Source::Local`

### Requirement: Cache-off opening is complete and timing-independent
A cache-off subscription SHALL skip stored and pending cache results and SHALL receive a complete fresh replay from each selected relay. Its result SHALL NOT depend on whether compatible-looking cache-using work was opened earlier. Relay work MAY be reused only when the subscription can still receive the same complete replay it would receive from a fresh request; otherwise a fresh physical REQ SHALL be opened.

#### Scenario: Matching cache-using subscription already reached EOSE
- **WHEN** a cache-using subscription for filters F has reached EOSE on R and a cache-off subscription for F starts
- **THEN** the cache-off subscription opens without cache results
- **AND** a fresh or replay-capable relay request gives it R's complete replay

#### Scenario: Cache policy changes while subscribed
- **WHEN** a live subscription changes from cache-using to cache-off
- **THEN** cache-only held results are removed
- **AND** selected relays are replayed completely under cache-off policy
