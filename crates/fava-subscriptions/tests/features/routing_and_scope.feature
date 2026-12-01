Feature: Routing live filters to relays under Scope rules
  fava-subscriptions routes live filters through fava-routing as destinations stream in,
  respects use_relays(false), combines additive on_relays with routed destinations, skips
  routers under exclusive only_on_relays, and updates or releases relay demand as filters change.

  # FR-001: 986/transcript^983 (2026-09-09), 1187/transcript^243 (2026-09-14), 48277/transcript^306 (2026-10-17)
  @FR-001
  Scenario: Streaming routes open per-relay requests with narrowed filters as destinations arrive
    Given a streaming router mapping authors to relays
      | alice | r1 |
    When a subscription opens for kind 0 authors "alice,bob" with default scope
    Then the active requests ask relays "r1"
    And relay "r1" is asked for kind 0 authors "alice"
    When the router updates its author-to-relay map
      | alice | r1 |
      | bob   | r2 |
    Then the active requests eventually ask relays "r1,r2"
    And relay "r1" is asked for kind 0 authors "alice"
    And relay "r2" is asked for kind 0 authors "bob"

  # FR-002: 1190/transcript^108 (2026-09-15), 1049/transcript^792 (2026-09-17)
  @FR-002
  Scenario: Cache-only scope with use_relays(false) opens no requests and consults no routers
    Given a streaming router mapping authors to relays
      | alice | r1 |
    When a subscription opens for kind 1 with use_relays disabled
    Then the active requests are empty
    And the relay factory was called 0 times
    And the router was consulted 0 times

  # FR-003: 5/transcript^4044 (2026-10-07), scope.md L853 (2026-11-02)
  @FR-003
  Scenario: Additive on_relays asks explicit relays alongside routed destinations
    Given a streaming router mapping authors to relays
      | alice | r2 |
      | bob   | r1 |
    When a subscription opens for kind 0 authors "alice,bob" with on_relays "r1"
    Then the active requests ask relays "r1,r2"
    And relay "r1" is asked for kind 0 authors "alice,bob"
    And relay "r2" is asked for kind 0 authors "alice"

  # FR-003: 5/transcript^4044, ^4051 (2026-10-07), db811207 (2026-10-28)
  @FR-003
  Scenario: Exclusive only_on_relays skips routers and clears prior on_relays
    Given a streaming router mapping authors to relays
      | alice | r3 |
    When a subscription opens for kind 0 authors "alice" with on_relays "r1" then exclusive relays "r2"
    Then the active requests ask relays "r2"
    And the router was consulted 0 times
    When a second subscription opens for kind 0 authors "alice" with empty exclusive relays
    Then the second subscription has no active requests
    And the router was consulted 0 times

  # FR-004: d79e31a4 (2026-09-10), 01a07702 (2026-09-06)
  @FR-004
  Scenario: Live filter updates refilter held requests and empty filters release demand
    Given a subscription on exclusive relays "r1" for kind 1
    Then relay "r1" has received 1 wire REQ
    And relay "r1" is asked for kind 1
    When the live filters change to kind 0
    Then relay "r1" is eventually asked for kind 0
    When the live filters become empty
    Then the active requests eventually become empty
    And every wire REQ on relay "r1" is eventually closed
