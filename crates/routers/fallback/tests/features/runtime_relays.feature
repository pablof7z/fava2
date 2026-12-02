Feature: Runtime fallback relay configuration
  FallbackRouter accepts initial relays in FallbackRouter::build(relays), exposes its live relay set through
  Fava::router::<FallbackRouter>(), and supports runtime add, remove, and set. Additions wake open
  routes; removals and replaced-away relays affect only routes opened later because routes only
  grow.

  # FR-001, FR-006: 48790/transcript^473, ^537 (2026-10-28), 48994/transcript^1061, ^1219, ^1444 (2026-11-03)
  @FR-001 @FR-006
  Scenario: Starting empty and adding a fallback relay wakes an open route
    Given a routed setup with FallbackRouter installed
    Then the fallback router has no relays
    When a routed read opens for kind 1 by authors "alice"
    Then the open route has no destinations
    When relay "wss://late.example" is added to the fallback router
    Then the fallback router relays are "wss://late.example"
    And the open route sends kind 1 for authors "alice" to "wss://late.example"

  # FR-006: 48994/transcript^1061, ^1219 (2026-11-03)
  @FR-006
  Scenario: Removing a fallback relay keeps open routes intact and omits it from later routes
    Given a routed setup with FallbackRouter installed
    And the fallback router relays are set to "wss://a.example, wss://b.example"
    When a routed read opens for kind 1 by authors "alice"
    And relay "wss://a.example" is removed from the fallback router
    And a second routed read opens for kind 1 by authors "alice"
    Then the fallback router relays are "wss://b.example"
    And the open route still selects "wss://a.example"
    And the second route does not select "wss://a.example"
    And the second route sends kind 1 for authors "alice" to "wss://b.example"

  # FR-006: 48994/transcript^1061, ^1219, ^1260 (2026-11-03)
  @FR-006
  Scenario: Replacing fallback relays adds new ones to open routes and replaces the set for later routes
    Given a routed setup with FallbackRouter installed
    And the fallback router has relay "wss://a.example"
    When a routed read opens for kind 1 by authors "alice"
    And the fallback router relays are replaced with "wss://b.example"
    And a second routed read opens for kind 1 by authors "alice"
    Then the fallback router relays are "wss://b.example"
    And the open route sends kind 1 for authors "alice" to "wss://b.example"
    And the open route still selects "wss://a.example"
    And the second route does not select "wss://a.example"
    And the second route sends kind 1 for authors "alice" to "wss://b.example"
