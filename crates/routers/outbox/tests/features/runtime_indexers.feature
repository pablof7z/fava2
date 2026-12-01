Feature: Runtime indexer configuration
  Apps can install OutboxRouter empty and manage its indexers at runtime via relays(), add, remove,
  and set. Additions wake open routes and query pending pubkeys; removals end pending searches and
  take effect on routes opened later while keeping relays already added to open routes.

  # FR-001, FR-008: 48790/transcript^537 (2026-10-28), 48994/transcript^1219 (2026-11-03)
  @FR-001 @FR-008
  Scenario: Starting with no indexers leaves unknown authors pending until an indexer is added
    Given OutboxRouter installed with no indexers
    And indexer "wss://indexer.example" holds alice's write relays "wss://alice-write.example"
    Then the outbox router's relays are empty
    When a routed read opens for kind 1 by authors "alice"
    Then the open route is not yet finished
    And no indexer REQ has been sent
    When indexer "wss://indexer.example" is added to the outbox router
    Then the outbox router's relays are "wss://indexer.example"
    When discovery finishes on the open route
    Then the open route selects relays "wss://alice-write.example"

  # FR-008: 48994/transcript^1219 (2026-11-03)
  @FR-008
  Scenario: Removing an unanswered indexer concludes discovery when all remaining indexers have answered
    Given OutboxRouter installed with indexers "wss://idx-a.example, wss://idx-b.example"
    And indexer "wss://idx-b.example" becomes silent
    When a routed read opens for kind 1 by authors "alice"
    And both indexers have received the lookup REQ
    Then the open route is not yet finished
    When indexer "wss://idx-b.example" is removed from the outbox router
    Then the outbox router's relays are "wss://idx-a.example"
    When discovery finishes on the open route
    Then the open route has no destinations

  # FR-005, FR-008: 6937/transcript^88 (2026-08-17), 48994/transcript^1260 (2026-11-03)
  @FR-005 @FR-008
  Scenario: Replacing indexers with set updates open kind-0 publications and routes later publications only to new indexers
    Given OutboxRouter installed with indexers "wss://idx-a.example"
    And indexer "wss://idx-a.example" holds alice's write relays "wss://w1.example"
    When a routed publication opens for kind 0 by alice
    And discovery finishes on the open route
    Then the open route selects relays "wss://idx-a.example, wss://w1.example"
    When the outbox router indexers are replaced with "wss://idx-b.example"
    And the open route updates to include "wss://idx-b.example"
    Then the outbox router's relays are "wss://idx-b.example"
    And the open route selects relays "wss://idx-a.example, wss://idx-b.example, wss://w1.example"
    When a second routed publication opens for kind 0 by alice
    And discovery finishes on the second route
    Then the second route selects relays "wss://idx-b.example, wss://w1.example"
