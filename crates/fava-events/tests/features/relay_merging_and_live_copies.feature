Feature: Relay merging, live event sharing, intended relays, and stopped publications
  fava-events unions confirmed relays in EventWithRelays, shares one live Arc<Event> across
  delivery, query, and event lookup, forwards temporary intended relays separately from confirmed
  provenance, and removes unconfirmed publications when stopped.

  # FR-003, FR-005: 11308/transcript^93 (2026-07-29), 48262/transcript^18 (2026-10-20), 6f7b4939 side-convo L70 & L79 (2026-10-23)
  @FR-003 @FR-005
  Scenario: Same-ID arrivals across relays merge relays and share one live event copy
    Given fava-events is running
    When relay "wss://relay-a.example" sends Alice's valid note "shared"
    And relay "wss://relay-b.example" sends a copy of "shared" with matching signature
    And fava-events finishes processing
    Then querying "shared" by id returns content "shared" with relays "wss://relay-a.example, wss://relay-b.example"
    And delivery, query, and event lookup for "shared" share the same live event instance

  # FR-006: 6f7b4939 side-convo L162 (2026-10-23)
  @FR-006
  Scenario: Stopping an unconfirmed publication removes it while relay confirmation restores and protects it
    Given fava-events is running
    And Alice's local note "local-pub" without relays has been processed
    When publication of "local-pub" is stopped
    And fava-events finishes processing
    Then a removal for "local-pub" was emitted
    And querying "local-pub" by id returns nothing
    When relay "wss://relay-a.example" sends the signed copy of "local-pub"
    And fava-events finishes processing
    Then "local-pub" was emitted and is queryable with relays "wss://relay-a.example"
    When publication of "local-pub" is stopped
    And fava-events finishes processing
    Then no new change was emitted
    And querying "local-pub" by id returns content "local-pub" with relays "wss://relay-a.example"

  # FR-003, FR-012: 48267/transcript^1500 (2026-10-23), 50744/transcript^287 & ^458 (2026-11-09)
  @FR-003 @FR-012
  Scenario: Intended relays admit relay-restricted queries without polluting confirmed relays
    Given fava-events is running
    And Alice's local note "optimistic" without relays has been processed
    When intended relays for "optimistic" are updated to "wss://relay-a.example"
    And fava-events finishes processing
    Then querying kind 1 restricted to "wss://relay-a.example" returns "optimistic" with no confirmed relays
    And querying kind 1 restricted to "wss://relay-b.example" returns nothing
