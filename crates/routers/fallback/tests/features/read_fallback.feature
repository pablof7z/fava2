Feature: Last-router read fallback
  fava-router-fallback runs as an ordinary router listed last. For reads it covers only authors not
  already covered by earlier destinations' covers, ignores empty-covers destinations such as
  fava-router-app, takes authorless filters only when uncarried, and never causes an already-opened
  fallback destination to be closed when late coverage arrives.

  # FR-001, FR-002: 794/transcript^617, ^1431 (2026-09-10), 1184/transcript^36 (2026-09-10)
  @FR-001 @FR-002
  Scenario: Covering only authors left uncovered by earlier routers
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers authors "alice" on "wss://alice.example" for kind 1
    When a routed read opens for kind 1 by authors "alice, bob"
    Then the open route sends kind 1 for authors "alice" to "wss://alice.example"
    And the open route sends kind 1 for authors "bob" to "wss://fallback.example"

  # FR-002: 794/transcript^617, ^1431 (2026-09-10)
  @FR-002
  Scenario: Staying silent when earlier routers already cover every author
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers authors "alice" on "wss://alice.example" for kind 1
    And the earlier router covers authors "bob" on "wss://bob.example" for kind 1
    When a routed read opens for kind 1 by authors "alice, bob"
    Then the open route does not select "wss://fallback.example"

  # FR-002: 794/transcript^1431 (2026-09-10)
  @FR-002
  Scenario: Earlier destinations with empty covers do not suppress author fallback
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router emits "wss://app.example" with empty covers for kind 1 by authors "alice, bob"
    And the earlier router covers authors "alice" on "wss://alice.example" for kind 1
    When a routed read opens for kind 1 by authors "alice, bob"
    Then the open route sends kind 1 for authors "alice, bob" to "wss://app.example"
    And the open route sends kind 1 for authors "bob" to "wss://fallback.example"

  # FR-003: 794/transcript^617 (2026-09-10), routing.md A18
  @FR-003
  Scenario: Covering an authorless read filter only when no earlier destination carries it
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    When a routed read opens for authorless kind 1
    Then the open route sends authorless kind 1 to "wss://fallback.example"
    When the earlier router carries authorless kind 1 on "wss://app.example"
    And a second routed read opens for authorless kind 1
    Then the second route does not select "wss://fallback.example"
    And the second route sends authorless kind 1 to "wss://app.example"

  # FR-005: 986/transcript^1151 (2026-09-09), 794/transcript^995 (2026-09-10)
  @FR-005
  Scenario: Keeping an already-opened fallback destination when late author coverage arrives
    Given a routed setup with an earlier router and FallbackRouter installed last
    And the fallback router has relay "wss://fallback.example"
    And the earlier router covers authors "alice" on "wss://alice.example" for kind 1
    When a routed read opens for kind 1 by authors "alice, bob"
    Then the open route sends kind 1 for authors "bob" to "wss://fallback.example"
    When the earlier router later discovers read coverage for authors "bob" on "wss://bob.example" for kind 1
    Then the open route sends kind 1 for authors "bob" to "wss://bob.example"
    And the open route still selects "wss://fallback.example"
    When a second routed read opens for kind 1 by authors "alice, bob"
    Then the second route does not select "wss://fallback.example"
