Feature: Merging subscriptions and live updates
  fava-feed merges multiple unstarted subscriptions into one deduplicated newest-first list,
  grows past the initial limit on live arrivals after EOSE, and applies deletions and
  replaceable-event updates immediately.

  # FR-001: 48872/transcript^9 (2026-10-29), 48909/transcript^1863 (2026-11-02), 1911/transcript^1762 (2026-08-24)
  @FR-001
  Scenario: Merging multiple subscriptions across relays newest first without duplicates
    Given relay "a" stores notes by alice at times "10, 20, 30"
    And relay "b" stores the same note at time 20 from relay "a"
    And relay "b" stores notes by alice at times "25, 35"
    When a feed opens over alice's notes on relays "a, b"
    Then the feed eventually has events at times "35, 30, 25, 20, 10"
    And the feed has no duplicate event ids

  # FR-002: 48262/transcript^2654 (2026-10-21)
  @FR-002
  Scenario: Live arrivals after EOSE grow the feed past its initial limit
    Given relay "a" stores notes by alice at times "10, 20, 30, 40"
    When a feed opens over alice's notes on relays "a" with limit 2
    And all feed heads answer EOSE
    Then the feed eventually has events at times "40, 30"
    When relay "a" pushes a live note by alice at time 50
    Then the feed eventually has events at times "50, 40, 30"

  # FR-002: 9060/transcript^95 (2026-08-18), 14818/transcript^478 (2026-06-19)
  @FR-002
  Scenario: Deleting or replacing an event updates the feed immediately
    Given relay "a" stores notes by alice at times "30, 20"
    And relay "a" stores a kind 0 event by alice at time 10 with content "v1"
    When a feed opens over alice's kinds "1, 0" on relays "a"
    Then the feed eventually has events at times "30, 20, 10"
    When alice deletes the note at time 20
    Then the feed eventually has events at times "30, 10"
    When relay "a" pushes a kind 0 event by alice at time 25 with content "v2"
    Then the feed eventually has events at times "30, 25"
    And the feed event at time 25 has content "v2"
    And the feed has no duplicate event ids
