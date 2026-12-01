Feature: Operation sessions and immutable scopes
  A Scope carries who an operation acts as (a signer directly, or a read-only public key with no
  signer) and composes immutably by value without mutating earlier scopes.

  # FR-001: 48994/transcript^550 (2026-11-02), 5/transcript^4044 (2026-10-07)
  @FR-001
  Scenario: Default scope has no session, enables relays and routing, and has a delivery path
    Given a default scope
    Then the scope has no session
    And the scope has no signer
    And relay work is enabled
    And router discovery is enabled
    And the on-relays are empty
    And the work relays are empty
    And read admission is unrestricted
    And the scope has a delivery path

  # FR-002: 9e90f901 L10 (2026-10-28), 48994/transcript^511,^550 (2026-11-02)
  @FR-002
  Scenario: Attaching a signer session exposes both its public key and signer
    Given a default scope
    When alice's signer session is attached
    Then the scope session public key is alice
    And the scope provides a signer for alice

  # FR-002: 58f13296 L10 (2026-11-02), 48994/transcript^550 (2026-11-02)
  @FR-002
  Scenario: Attaching a read-only public key session exposes its key with no signer
    Given a default scope
    When bob's read-only session is attached
    Then the scope session public key is bob
    And the scope has no signer

  # FR-002, FR-007: db811207 L646,L763 (2026-10-28), 1193/transcript^360 (2026-09-17)
  @FR-002 @FR-007
  Scenario: Deriving a new scope from a base scope leaves the original scope unchanged
    Given a default scope
    When alice's signer session is attached
    And the additive relays are set to
      | wss://one.example |
    And the current scope is saved as the base scope
    And bob's read-only session is attached
    And the exclusive relays are set to
      | wss://two.example |
    Then the scope session public key is bob
    And the scope has no signer
    And router discovery is disabled
    And read admission is restricted to
      | wss://two.example |
    And the base scope still has alice's signer session
    And the base scope still has additive relays
      | wss://one.example |
    And the base scope still has router discovery enabled
    And the base scope still has unrestricted read admission
