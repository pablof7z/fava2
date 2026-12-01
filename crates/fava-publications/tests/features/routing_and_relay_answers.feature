Feature: Incremental routing, exclusivity, and per-relay factual answers
  Exclusive relay scopes bypass routers and ignore on_relays. Non-exclusive scopes deliver to
  on_relays immediately and add router-discovered targets as they arrive without blocking on
  offline relays. Each relay's first factual Accepted or Refused answer preserves its exact OK
  message and updates Live<PublicationState>, on_event, and on_intended_relays.

  # FR-007: 5/transcript^4044, 5/transcript^4051
  @FR-007
  Scenario: Exclusive relay set ignores on_relays and skips routers
    Given an open publications instance with delivery started and a counting router
    And an already-signed event by alice with content "exclusive only"
    When alice publishes that signed event with on_relays "wss://ignored.example" and exclusive_relays "wss://only.example"
    Then publishing succeeds
    And the counting router was opened 0 times
    And the publication has routing_finished true
    And the publication targets are
      | wss://only.example |
    And the publication eventually reaches relay "wss://only.example" as accepted
    And relay "wss://ignored.example" received 0 connection attempts

  # FR-007, FR-008: 794/transcript^402, docs/specs/publications.md L1183
  @FR-007 @FR-008
  Scenario: Non-exclusive publishing sends to on_relays immediately and adds routed relays incrementally
    Given an open publications instance with delivery started and a dynamic router
    And relay "wss://slow.example" is silent
    And an already-signed event by alice with content "routed note"
    When alice publishes that signed event with on_relays "wss://slow.example"
    Then publishing succeeds
    And relay "wss://slow.example" eventually receives a connection attempt
    And the publication has routing_finished false
    When the dynamic router adds relay "wss://routed.example" and finishes
    Then the publication eventually has routing_finished true
    And the publication eventually reaches relay "wss://routed.example" as accepted
    And the publication targets are
      | wss://routed.example |
      | wss://slow.example   |

  # FR-008, FR-009: 9060/transcript^26, 9060/transcript^47, 794/transcript^2935
  @FR-008 @FR-009
  Scenario: Per-relay factual Accepted and Refused answers preserve messages, settle once, and drive Live progress
    Given an open publications instance
    And an already-signed event by alice with content "multi-relay"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
      | wss://r2.example |
    Then publishing succeeds
    And the publication's live view watches for changes
    When relay "wss://r1.example" answers accepted with "stored ok"
    Then the live view wakes with an update
    And the publication's live state shows relay "wss://r1.example" as "accepted: stored ok"
    And the publication's live state shows relay "wss://r2.example" as "waiting"
    And on_event emitted the publication event with confirmed relays
      | wss://r1.example |
    And on_intended_relays projected the publication event with relays
      | wss://r2.example |
    And the publication is not terminal
    When relay "wss://r1.example" answers refused with "too late"
    Then the publication's live state shows relay "wss://r1.example" as "accepted: stored ok"
    And on_event did not emit a new event
    When relay "wss://r2.example" answers refused with "blocked: paywall"
    Then the publication's live state shows relay "wss://r2.example" as "refused: blocked: paywall"
    And on_event did not emit a new event
    And on_intended_relays projected the publication event with relays
    And the publication is terminal
