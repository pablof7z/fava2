Feature: Staged discovery and LRU lookup memory
  fava-router-outbox streams destinations for known pubkeys immediately without waiting for slower
  indexer lookups, concludes discovery when indexers answer EOSE, and remembers both found relay
  lists and known-empty results in memory so subsequent routes do not re-query indexers.

  # FR-006: 1153/transcript^616 (2026-09-03), 5/transcript^2532 (2026-10-06), 794/transcript^995 (2026-09-10)
  @FR-006
  Scenario: Known pubkeys route immediately while slower indexer lookups remain pending
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://alice-write.example"
    And alice's relay list is already resolved in OutboxRouter memory
    And indexer "wss://indexer.example" becomes silent
    When a routed publication opens for kind 1 by alice tagging "bob"
    Then immediately the open route selects relays "wss://alice-write.example"
    And the open route is not yet finished
    When indexer "wss://indexer.example" pushes bob's read relays "wss://bob-read.example"
    And discovery finishes on the open route
    Then the open route selects relays "wss://alice-write.example, wss://bob-read.example"

  # FR-007: 11308/transcript^43 (2026-07-28), 794/transcript^10619 (2026-09-13)
  @FR-007
  Scenario: Indexer EOSE with no relay list finishes discovery and caches the empty result
    Given OutboxRouter installed with indexers "wss://indexer.example"
    When a routed read opens for kind 1 by authors "alice"
    And discovery finishes on the open route
    Then the open route has no destinations
    And indexer "wss://indexer.example" has received 1 REQ in total
    When a second routed read opens for kind 1 by authors "alice"
    And discovery finishes on the second route
    Then the second route has no destinations
    And indexer "wss://indexer.example" has received 1 REQ in total

  # FR-007: 794/transcript^9785 (2026-09-12), 794/transcript^10619 (2026-09-13)
  @FR-007
  Scenario: Cached relay lists serve subsequent routes from memory without re-querying indexers
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://alice-write.example"
    When a routed read opens for kind 1 by authors "alice"
    And discovery finishes on the open route
    Then the open route selects relays "wss://alice-write.example"
    And indexer "wss://indexer.example" has received 1 REQ in total
    When a second routed read opens for kind 1 by authors "alice"
    And discovery finishes on the second route
    Then the second route selects relays "wss://alice-write.example"
    And indexer "wss://indexer.example" has received 1 REQ in total
