Feature: Relay-scoped admission for confirmed and intended relays
  Relay associations determine whether a relay-scoped observation admits an event without entering
  the observation output. A later relay arrival admits newly eligible non-holding views without
  re-notifying holders, and temporary intended publishing relays admit scoped views until either
  confirmed or retracted.

  # FR-002, FR-006: 48262/transcript^2461 (2026-10-21), 48262/transcript^3460 (2026-10-22)
  @FR-002 @FR-006
  Scenario: A later relay association admits a newly eligible scoped observation without notifying existing holders
    Given I open observation "unrestricted" for kind 1
    And I open observation "relay-b" for kind 1 admitted from relay "wss://b.example"
    When Alice's kind-1 note "r1" arrives at time 10 from relay "wss://a.example"
    Then observation "unrestricted" has received 1 change
    And observation "unrestricted" holds "r1"
    And observation "relay-b" has received 0 changes
    When "r1" arrives again from relay "wss://b.example"
    Then observation "relay-b" has received 1 change
    And observation "relay-b" holds "r1"
    And observation "unrestricted" has received 1 change

  # FR-006: 50744/transcript^458 (2026-11-09)
  @FR-006
  Scenario: Intended publishing relays admit scoped observations until confirmed or retracted
    Given I open observation "relay-a" for kind 1 admitted from relay "wss://a.example"
    And I open observation "relay-b" for kind 1 admitted from relay "wss://b.example"
    When Alice's local kind-1 note "p1" arrives at time 10 with no confirmed relays
    And publishing intentions for "p1" are set to "wss://a.example,wss://b.example"
    Then observation "relay-a" holds "p1"
    And observation "relay-b" holds "p1"
    When "p1" arrives again from relay "wss://a.example"
    And publishing intentions for "p1" are cleared
    Then observation "relay-a" holds "p1"
    And observation "relay-b"'s last change added nothing and removed only "p1"
    And observation "relay-b" holds nothing
