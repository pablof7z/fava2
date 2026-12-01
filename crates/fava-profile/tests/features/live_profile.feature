Feature: Live profile loading and publishing via Fava
  Asking for fava.profile(pubkey) starts a demand-driven kind 0 subscription without requiring
  a logged-in account, updates reactively on arrivals and replacements, closes on drop, and
  reflects Profile drafts published directly through fava.publish(profile).

  # FR-005: 9306/transcript^0, ^2 (2026-05-25), 8274/transcript^30, ^31 (2026-05-25), 10984/transcript^1 (2026-05-28), 8752/transcript^18 (2026-05-30)
  @FR-005
  Scenario: Live profile subscribes to kind 0 without login, tracks replacements, and closes on drop
    Given a Fava instance routed to "wss://relay.example" with no logged-in account
    When the app asks for alice's live profile
    Then the live profile is currently empty
    And Fava sends a kind 0 subscription request for alice to "wss://relay.example"
    When "wss://relay.example" pushes a signed kind 0 profile for alice with name "Alice v1" at creation time 100
    Then the live profile shows name "Alice v1"
    When "wss://relay.example" pushes a signed kind 0 profile for alice with name "Alice v2" at creation time 200
    Then the live profile shows name "Alice v2"
    When the live profile handle is dropped
    Then Fava closes the kind 0 subscription on "wss://relay.example"

  # FR-001, FR-005, FR-007: 49962/transcript^18, ^262, ^491 (2026-11-04/05)
  @FR-001 @FR-005 @FR-007
  Scenario: Publishing a Profile draft via fava.publish makes it live for its author only
    Given a Fava instance routed to "wss://relay.example" with alice logged in
    When alice publishes a new profile with name "Alice" and about "Nostr builder" via fava.publish
    Then asking for alice's live profile shows name "Alice" and about "Nostr builder"
    And asking for bob's live profile is empty
