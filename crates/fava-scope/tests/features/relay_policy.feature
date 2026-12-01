Feature: Relay selection, passive observation, and delivery path
  fava-scope distinguishes additive explicit relays (which supplement routers) from exclusive
  relays (which clear on-relays, suppress routers, and define read admission), supports disabling
  relay work for passive observation, and reports whether a publication has a delivery path.

  # FR-003: 9449/transcript^10 (2026-08-17), 1049/transcript^678,^930 (2026-09-17), 5/transcript^4044 (2026-10-07)
  @FR-003
  Scenario: Additive on-relays supplement routers without restricting read admission
    Given a default scope
    When the additive relays are set to
      | wss://one.example |
      | wss://two.example |
    Then the on-relays are
      | wss://one.example |
      | wss://two.example |
    And the work relays are
      | wss://one.example |
      | wss://two.example |
    And router discovery is enabled
    And read admission is unrestricted
    And the scope has a delivery path

  # FR-004: 1049/transcript^930 (2026-09-17), 5/transcript^4044,^4051 (2026-10-07), db811207 L646 (2026-10-28)
  @FR-004
  Scenario: Exclusive relays clear on-relays, suppress routers, and define work and read admission
    Given a default scope
    When the additive relays are set to
      | wss://one.example |
    And the exclusive relays are set to
      | wss://two.example   |
      | wss://three.example |
    Then the on-relays are empty
    And the work relays are
      | wss://two.example   |
      | wss://three.example |
    And read admission is restricted to
      | wss://two.example   |
      | wss://three.example |
    And router discovery is disabled
    And the scope has a delivery path

  # FR-004, FR-006: 1193/transcript^1827 (2026-09-18), 5/transcript^4044 (2026-10-07)
  @FR-004 @FR-006
  Scenario: An empty exclusive relay set suppresses routers and leaves no delivery path
    Given a default scope
    When the exclusive relays are set to empty
    Then the work relays are empty
    And read admission is restricted to the empty set
    And router discovery is disabled
    And the scope has no delivery path

  # FR-005, FR-006: 1190/transcript^108 (2026-09-15), 1193/transcript^1827 (2026-09-18)
  @FR-005 @FR-006
  Scenario: Disabling relay work stops routing and publishing without restricting read admission
    Given a default scope
    When relay work is disabled
    Then relay work is disabled
    And router discovery is disabled
    And read admission is unrestricted
    And the scope has no delivery path

  # FR-004, FR-005, FR-006: 1049/transcript^792 (2026-09-17), 1193/transcript^1827 (2026-09-18)
  @FR-004 @FR-005 @FR-006
  Scenario: Passive observation on exclusive relays disables relay work while preserving admission
    Given a default scope
    When the exclusive relays are set to
      | wss://one.example |
      | wss://two.example |
    And relay work is disabled
    Then relay work is disabled
    And router discovery is disabled
    And read admission is restricted to
      | wss://one.example |
      | wss://two.example |
    And the scope has no delivery path
