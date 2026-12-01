Feature: Outbox read routing
  fava-router-outbox discovers authors' and tagged pubkeys' kind 10002 relay lists from configured
  indexers via ordinary subscriptions, selects at most two overlap-minimizing relays per pubkey,
  narrows each relay's filter to the pubkeys it serves, and keeps kind 1xxxx/0 reads on normal
  author write relays rather than indexers.

  # FR-001, FR-002: 50706/transcript^1467 (2026-11-04), 164/transcript^3001 (2026-09-14), 10794/transcript^35 (2026-08-19)
  @FR-001 @FR-002
  Scenario: Author reads discover kind 10002 from indexers and route to write relays
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's relay list
      | relay                     | marker |
      | wss://alice-read.example  | read   |
      | wss://alice-write.example | write  |
      | wss://alice-both.example  | both   |
    When a routed read opens for kind 1 by authors "alice"
    And discovery finishes on the open route
    Then indexer "wss://indexer.example" received a kind 10002 REQ for "alice"
    And the open route selects relays "wss://alice-both.example, wss://alice-write.example"
    And on the open route "wss://alice-write.example" receives kind 1 for authors "alice"
    And on the open route "wss://alice-both.example" receives kind 1 for authors "alice"

  # FR-002: 10794/transcript^35 (2026-08-19), 1184/transcript^66 (2026-09-10)
  @FR-002
  Scenario: Author reads minimize relay overlap while selecting at most two relays per author
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://r1.example, wss://r2.example, wss://r3.example, wss://r4.example"
    And indexer "wss://indexer.example" holds bob's write relays "wss://r1.example, wss://r3.example, wss://r5.example, wss://r6.example"
    And indexer "wss://indexer.example" holds carol's write relays "wss://r2.example, wss://r3.example, wss://r7.example"
    And relay lists for "alice, bob, carol" are already resolved in OutboxRouter memory
    When a routed read opens for kind 1 by authors "alice, bob, carol"
    And discovery finishes on the open route
    Then the open route selects relays "wss://r1.example, wss://r2.example, wss://r3.example"
    And on the open route "wss://r3.example" receives kind 1 for authors "alice, bob, carol"
    And on the open route "wss://r1.example" receives kind 1 for authors "alice, bob"
    And on the open route "wss://r2.example" receives kind 1 for authors "carol"

  # FR-003: 140/transcript^830 (2026-09-24)
  @FR-003
  Scenario: Tagged #p reads without authors route to tagged pubkeys' read relays
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's relay list
      | relay                     | marker |
      | wss://alice-read.example  | read   |
      | wss://alice-write.example | write  |
    And indexer "wss://indexer.example" holds bob's relay list
      | relay                   | marker |
      | wss://bob-read.example  | read   |
      | wss://bob-write.example | write  |
    When a routed read opens for kind 1 tagged #p "alice, bob"
    And discovery finishes on the open route
    Then the open route selects relays "wss://alice-read.example, wss://bob-read.example"
    And on the open route "wss://alice-read.example" receives kind 1 tagged #p "alice"
    And on the open route "wss://bob-read.example" receives kind 1 tagged #p "bob"

  # FR-005: 9417d933 line 1360 (2026-11-06)
  @FR-005
  Scenario: Reads of kind 10000 and kind 0 route to author write relays rather than indexers
    Given OutboxRouter installed with indexers "wss://indexer.example"
    And indexer "wss://indexer.example" holds alice's write relays "wss://alice-write.example"
    When a routed read opens for kind 10000 by authors "alice"
    And discovery finishes on the open route
    Then the open route selects relays "wss://alice-write.example"
    When a second routed read opens for kind 0 by authors "alice"
    And discovery finishes on the second route
    Then the second route selects relays "wss://alice-write.example"
