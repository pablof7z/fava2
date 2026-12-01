Feature: Ordered router pipeline and coverage handoff
  fava-routing runs installed routers in order for both reads and publications, passes each request
  untouched, hands earlier picks (with their covers pubkey sets) to later routers, and merges
  selected relays and filters additively without protocol, kind, or router-name knowledge.

  # FR-001, FR-002: 794/transcript^617, ^1431 (2026-09-10), 1184/transcript^36, ^66, ^74 (2026-09-10)
  @FR-001 @FR-002
  Scenario: Later router covers only read authors left uncovered by earlier routers
    Given a routing engine configured with routers
      | kind          | name     | relay                | authors |
      | static-cover  | primary  | wss://alice.example  | alice   |
      | cover-rest    | fallback | wss://fallback.example |       |
    When a read route opens for authors "alice, bob"
    Then the route is finished
    And the route selects relays
      | relay                  |
      | wss://alice.example    |
      | wss://fallback.example |
    And relay "wss://alice.example" receives read filters for author sets
      | authors |
      | alice   |
    And relay "wss://fallback.example" receives read filters for author sets
      | authors |
      | bob     |

  # FR-002: 794/transcript^1431 (2026-09-10)
  @FR-002
  Scenario: An included relay with empty covers stays in the route without blocking later routers
    Given a routing engine configured with routers
      | kind       | name     | relay                  | authors |
      | include    | app      | wss://app.example      |         |
      | cover-rest | fallback | wss://fallback.example |         |
    When a read route opens for authors "alice"
    Then the route is finished
    And the route selects relays
      | relay                  |
      | wss://app.example      |
      | wss://fallback.example |
    And relay "wss://app.example" receives read filters for author sets
      | authors |
      | alice   |
    And relay "wss://fallback.example" receives read filters for author sets
      | authors |
      | alice   |

  # FR-001, FR-004: 794/transcript^617, ^995 (2026-09-10)
  @FR-001 @FR-004
  Scenario: Multiple routers picking the same relay merge and deduplicate its filters
    Given a routing engine configured with routers
      | kind         | name   | relay               | authors |
      | static-cover | first  | wss://shared.example | alice  |
      | static-cover | second | wss://shared.example | bob    |
    When a read route opens for authors "alice, bob"
    Then the route is finished
    And the route selects relays
      | relay                |
      | wss://shared.example |
    And relay "wss://shared.example" receives read filters for author sets
      | authors |
      | alice   |
      | bob     |

  # FR-001, FR-002, FR-008: 794/transcript^402, ^617 (2026-09-10), 1184/transcript^66, ^74 (2026-09-10), 5/transcript^2532 (2026-10-06)
  @FR-001 @FR-002 @FR-008
  Scenario: Publications use the same ordered pipeline and recipients extracts valid p tags
    Given a routing engine configured with routers
      | kind         | name     | relay                  | authors |
      | static-cover | author   | wss://author.example   | alice   |
      | cover-rest   | fallback | wss://fallback.example |         |
    When a publication route opens for a kind 1 event by alice with tags
      | ["p", "{bob}"]                     |
      | ["p", "{carol}", "wss://hint.example"] |
      | ["p", "{carol}"]                   |
      | ["p", "not-a-valid-hex-pubkey"]    |
      | ["p"]                              |
    Then extracting publication recipients returns "bob, carol"
    And the routers received the publication event untouched
    And the route is finished
    And the route selects relays
      | relay                  |
      | wss://author.example   |
      | wss://fallback.example |
    And relay "wss://author.example" receives no read filters
    And relay "wss://fallback.example" receives no read filters

  # FR-001: 1184/transcript^74 (2026-09-10), 140/transcript^682 (2026-09-24)
  @FR-001
  Scenario: Arbitrary custom event kinds route through installed routers without kind-specific rules
    Given a routing engine configured with routers
      | kind    | name   | relay                | authors |
      | include | custom | wss://custom.example |         |
    When a publication route opens for a kind 12345 event by alice with no tags
    Then the routers received the publication event untouched
    And the route is finished
    And the route selects relays
      | relay                |
      | wss://custom.example |
    And relay "wss://custom.example" receives no read filters
