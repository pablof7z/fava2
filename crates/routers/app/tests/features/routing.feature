Feature: Always-included app relays for reads and publications
  fava-router-app puts an app's configured relays in every routed read (carrying all filters
  unnarrowed) and every routed publication (with no read filters), finishes immediately, and
  leaves covers empty so later routers still cover uncovered pubkeys.

  # FR-001, FR-004: 6937/transcript^88 (2026-08-17), 1153/transcript^208 (2026-09-03), 48994/transcript^550 (2026-11-02), 50706/transcript^1467 (2026-11-04)
  @FR-001 @FR-004
  Scenario: Routed read includes every configured app relay with all filters unnarrowed
    Given an app router built with relays
      | wss://app-a.example |
      | wss://app-b.example |
    When a read is routed with filters
      | kind | author | limit |
      | 1    | alice  |       |
      | 0    |        | 3     |
    Then the route finishes immediately
    And the route destinations are
      | wss://app-a.example |
      | wss://app-b.example |
    And every route destination carries all requested read filters unnarrowed

  # FR-002, FR-004: 6937/transcript^88 (2026-08-17), 1153/transcript^616 (2026-09-03), 50706/transcript^1467 (2026-11-04)
  @FR-002 @FR-004
  Scenario: Routed publication includes every configured app relay without read filters
    Given an app router built with relays
      | wss://app-a.example |
      | wss://app-b.example |
    When a kind 1 publication by alice tagging bob is routed
    Then the route finishes immediately
    And the route destinations are
      | wss://app-a.example |
      | wss://app-b.example |
    And no route destination carries read filters

  # FR-004: 10391/transcript^16 (2026-05-18), 50706/transcript^1467 (2026-11-04)
  @FR-004
  Scenario: Empty starting relay list routes nothing and finishes immediately
    Given an app router built with no relays
    When a read is routed with filters
      | kind | author | limit |
      | 1    | alice  |       |
    Then the route finishes immediately
    And the route has no destinations
    When a kind 1 publication by alice tagging bob is routed
    Then the route finishes immediately
    And the route has no destinations

  # FR-003: 794/transcript^1431 (2026-09-10), Pi 01a08ae6 (2026-09-10)
  @FR-003
  Scenario: App relays are additive on reads and leave covers empty for later routers
    Given an app router built with relays
      | wss://app.example |
    And a fallback router for "wss://fallback.example" is installed after it
    When a read is routed with filters
      | kind | author | limit |
      | 1    | alice  |       |
    Then the route finishes immediately
    And the app router claimed no covers on earlier destinations
    And the fallback router saw uncovered pubkeys
      | alice |
    And the route destinations are
      | wss://app.example      |
      | wss://fallback.example |

  # FR-003: 794/transcript^1431 (2026-09-10), Pi 01a08ae6 (2026-09-10)
  @FR-003
  Scenario: App relays are additive on publications and leave covers empty for later routers
    Given an app router built with relays
      | wss://app.example |
    And a fallback router for "wss://fallback.example" is installed after it
    When a kind 1 publication by alice tagging bob is routed
    Then the route finishes immediately
    And the app router claimed no covers on earlier destinations
    And the fallback router saw uncovered pubkeys
      | alice |
      | bob   |
    And the route destinations are
      | wss://app.example      |
      | wss://fallback.example |
