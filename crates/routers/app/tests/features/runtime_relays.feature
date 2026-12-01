Feature: Runtime inspection and updates on the installed AppRouter handle
  Apps retrieve the installed AppRouter handle from Fava without holding their own copy, read
  its live relay list via relays(), and update it at runtime via add, remove, and set. Open
  routes grow on additions and keep removed relays, while routes opened later see the new list.

  # FR-004, FR-005: 48994/transcript^1061, ^1093, ^1197 (2026-11-03), 50706/transcript^1467 (2026-11-04)
  @FR-004 @FR-005
  Scenario: Installed handles retrieved from Fava share one live relay list
    Given an app router built with relays
      | wss://app-a.example |
    When a second handle is retrieved from Fava
    And "wss://app-b.example" is added through the first handle
    Then the first handle reports relays
      | wss://app-a.example |
      | wss://app-b.example |
    And the second handle reports relays
      | wss://app-a.example |
      | wss://app-b.example |

  # FR-005, FR-006: 794/transcript^995 (2026-09-10), 48994/transcript^1061, ^1197 (2026-11-03)
  @FR-005 @FR-006
  Scenario: Adding a relay at runtime reaches already-open routes and future routes
    Given an app router built with relays
      | wss://app-a.example |
    And an open read route for kind 1 by alice
    When "wss://app-b.example" is added at runtime
    Then the first handle reports relays
      | wss://app-a.example |
      | wss://app-b.example |
    And the open route grows to destinations
      | wss://app-a.example |
      | wss://app-b.example |
    When a later read route is opened for kind 1 by alice
    Then the later route destinations are
      | wss://app-a.example |
      | wss://app-b.example |

  # FR-005, FR-006: 794/transcript^995 (2026-09-10), 48994/transcript^1061, ^1197 (2026-11-03)
  @FR-005 @FR-006
  Scenario: Removing a relay at runtime keeps open routes intact and affects only later routes
    Given an app router built with relays
      | wss://app-a.example |
      | wss://app-b.example |
    And an open read route for kind 1 by alice
    When "wss://app-a.example" is removed at runtime
    Then the first handle reports relays
      | wss://app-b.example |
    And the open route still has destinations
      | wss://app-a.example |
      | wss://app-b.example |
    When a later read route is opened for kind 1 by alice
    Then the later route destinations are
      | wss://app-b.example |

  # FR-005, FR-006: 794/transcript^995 (2026-09-10), 48994/transcript^1061, ^1197 (2026-11-03)
  @FR-005 @FR-006
  Scenario: Replacing the relay list adds new relays to open routes and replaces them for later routes
    Given an app router built with relays
      | wss://app-a.example |
    And an open read route for kind 1 by alice
    When the app relays are replaced with
      | wss://app-b.example |
      | wss://app-c.example |
    Then the first handle reports relays
      | wss://app-b.example |
      | wss://app-c.example |
    And the open route grows to destinations
      | wss://app-a.example |
      | wss://app-b.example |
      | wss://app-c.example |
    When a later read route is opened for kind 1 by alice
    Then the later route destinations are
      | wss://app-b.example |
      | wss://app-c.example |
