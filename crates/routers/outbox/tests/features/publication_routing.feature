Feature: Outbox publication routing
  fava-router-outbox routes publications to all of the author's write relays by default (or at most
  author_max_write_relays when configured), selects at most two overlap-minimizing read relays per
  p-tagged recipient, and includes configured indexers for kind 0, 3, and 10000..=19999 events.

  # FR-004: 17539/transcript^4554 (2026-08-11), 2716/transcript^3178 (2026-10-14)
  @FR-004
  Scenario: Publishing routes to all author write relays by default and caps recipients at two read relays
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://w1.example, wss://w2.example, wss://w3.example"
    And indexer "wss://indexer.example" holds bob's relay list
      | relay                | marker |
      | wss://b1.example     | read   |
      | wss://b2.example     | read   |
      | wss://b3.example     | read   |
      | wss://b4.example     | read   |
      | wss://b-write.example | write  |
    When a routed publication opens for kind 1 by alice tagging "bob"
    And discovery finishes on the open route
    Then the open route selects relays "wss://b1.example, wss://b2.example, wss://w1.example, wss://w2.example, wss://w3.example"

  # FR-004: 2716/transcript^3178 (2026-10-14)
  @FR-004
  Scenario: Configuring author_max_write_relays limits publication write relays without capping reads
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://w1.example, wss://w2.example, wss://w3.example"
    And author_max_write_relays is set to 2
    When a routed publication opens for kind 1 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://w1.example, wss://w2.example"
    When author_max_write_relays is cleared
    And the open route updates to include "wss://w3.example"
    Then the open route selects relays "wss://w1.example, wss://w2.example, wss://w3.example"
    When author_max_write_relays is set to 1
    And a second routed read opens for kind 1 by authors "alice"
    And discovery finishes on the second route
    Then the second route selects relays "wss://w1.example, wss://w2.example"

  # FR-005: 6937/transcript^88 (2026-08-17), 8210/transcript^4 (2026-05-19)
  @FR-005
  Scenario: Publishing kinds 0, 3, and 1xxxx includes configured indexers while kind 1 does not
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://w1.example"
    When a routed publication opens for kind 0 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://indexer.example, wss://w1.example"
    When a routed publication opens for kind 3 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://indexer.example, wss://w1.example"
    When a routed publication opens for kind 10002 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://indexer.example, wss://w1.example"
    When a routed publication opens for kind 1 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://w1.example"

  # FR-004: 17539/transcript^4554 (2026-08-11), 1184/transcript^66 (2026-09-10)
  @FR-004
  Scenario: Shared recipient read relays minimize publication fan-out across multiple recipients
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://w1.example"
    And indexer "wss://indexer.example" holds bob's read relays "wss://s1.example, wss://s2.example, wss://b1.example"
    And indexer "wss://indexer.example" holds carol's read relays "wss://s1.example, wss://s2.example, wss://c1.example"
    And relay lists for "alice, bob, carol" are already resolved in OutboxRouter memory
    When a routed publication opens for kind 1 by alice tagging "bob, carol"
    And discovery finishes on the open route
    Then the open route selects relays "wss://s1.example, wss://s2.example, wss://w1.example"
