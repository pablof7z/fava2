Feature: Automatic NIP-40 expiration
  fava-events drops events whose NIP-40 expiration has already passed on arrival and schedules
  automatic removal emissions when unexpired events reach their deadline.

  # FR-010: 794/transcript^8273 (2026-09-11), 2716/transcript^8565 (2026-10-18), 48858/transcript^512 (2026-10-28)
  @FR-010
  Scenario: An already-expired event is dropped on arrival
    Given fava-events is running
    When Alice's note "already-expired" that expired in the past arrives
    And fava-events finishes processing
    Then no new change was emitted
    And querying "already-expired" by id returns nothing

  # FR-010: 794/transcript^8273 (2026-09-11), 2716/transcript^8565 (2026-10-18), 48858/transcript^512 (2026-10-28)
  @FR-010
  Scenario: An active expiring event is automatically removed once its expiration passes
    Given fava-events is running
    When Alice's note "expiring-soon" with an imminent NIP-40 expiration arrives
    And fava-events finishes processing
    Then "expiring-soon" was emitted and is queryable by id
    When its expiration deadline passes without further input
    Then an automatic removal for "expiring-soon" was emitted
    And querying "expiring-soon" by id returns nothing
