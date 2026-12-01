Feature: Stopping delivery cleanly without losing facts
  Stopping a publication marks it stopped and terminal, cancels pending signing and unsettled
  relay sends, clears intended relays, fires on_stop once no other unfinished publication of the
  event remains, keeps the state inspectable, and continues recording late factual answers.

  # FR-010: 794/transcript^9785, docs/EXPLICIT_REQUIREMENTS.md L2396
  @FR-010
  Scenario: Stopping a waiting unsigned publication cancels signing, clears intentions, and emits on_stop
    Given an open publications instance with delivery started
    And a deferred async signer for alice
    When alice publishes a kind 1 builder with content "cancel me" using the deferred signer to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    When alice stops the publication
    Then the publication is stopped and terminal
    And relay "wss://r1.example" received 0 connection attempts
    And on_intended_relays projected the publication event with relays
    And on_stop emitted the publication event id
    And the publication remains inspectable by id

  # FR-010: docs/specs/publications.md A44
  @FR-010
  Scenario: Stopping one of two publications for the same event preserves the other's intentions until both stop
    Given an open publications instance
    And an already-signed event by alice with content "shared event"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    And alice republishes that signed event a second time to exclusive relays
      | wss://r1.example |
      | wss://r2.example |
    And alice stops the first publication
    Then on_stop emitted 0 stops
    And on_intended_relays projected the publication event with relays
      | wss://r1.example |
      | wss://r2.example |
    When alice stops the second publication
    Then on_intended_relays projected the publication event with relays
    And on_stop emitted the publication event id

  # FR-009, FR-010: 794/transcript^9785, docs/EXPLICIT_REQUIREMENTS.md L2400
  @FR-009 @FR-010
  Scenario: A late factual acceptance after stop is still recorded and emitted
    Given an open publications instance
    And an already-signed event by alice with content "late confirmation"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    And alice stops the publication
    Then the publication is stopped and terminal
    When relay "wss://r1.example" answers accepted with "late ok"
    Then the publication is stopped and terminal
    And the publication's live state shows relay "wss://r1.example" as "accepted: late ok"
    And on_event emitted the publication event with confirmed relays
      | wss://r1.example |
