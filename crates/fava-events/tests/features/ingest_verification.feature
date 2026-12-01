Feature: Verify-once ingest and signature comparison on repeat arrivals
  fava-events verifies unseen relay-shown events once before storing or emitting them, compares
  signatures against the held verified copy on repeats from other relays, and accepts unsigned
  local events until a signed copy upgrades them.

  # FR-001: 10871/transcript^5 (2026-07-12), 6937/transcript^47 (2026-08-17), bba0338f L114 (2026-10-26)
  @FR-001
  Scenario: Forged relay events are rejected while valid relay events are accepted
    Given fava-events is running
    When relay "wss://relay-a.example" sends Alice's note "forged-sig" with a bad signature
    And relay "wss://relay-a.example" sends Alice's note "forged-id" with a mismatched id
    And relay "wss://relay-a.example" sends Alice's valid note "good"
    And fava-events finishes processing
    Then "forged-sig" was neither emitted nor stored
    And "forged-id" was neither emitted nor stored
    And "good" was emitted and is queryable with relays "wss://relay-a.example"

  # FR-002, FR-003: 17628/transcript^8 (2026-08-12), 6937/transcript^65 (2026-08-17), 48912/transcript^446 & ^579 (2026-11-01)
  @FR-002 @FR-003
  Scenario: A second relay sending a matching signature reuses the held event and merges relays
    Given fava-events is running
    And relay "wss://relay-a.example" has delivered Alice's valid note "original"
    When relay "wss://relay-b.example" sends a copy of "original" with matching signature and altered content "tampered"
    And fava-events finishes processing
    Then the latest change for "original" carries content "original" and relay "wss://relay-b.example"
    And querying "original" by id returns content "original" with relays "wss://relay-a.example, wss://relay-b.example"

  # FR-002: 17628/transcript^8 (2026-08-12), 6937/transcript^65 (2026-08-17), 48912/transcript^579 (2026-11-01)
  @FR-002
  Scenario: A second relay sending a different signature is skipped without crediting that relay
    Given fava-events is running
    And relay "wss://relay-a.example" has delivered Alice's valid note "original"
    When relay "wss://relay-b.example" sends a copy of "original" with a different signature
    And fava-events finishes processing
    Then no new change was emitted
    And querying "original" by id returns content "original" with relays "wss://relay-a.example"

  # FR-001, FR-004: 1190/transcript^157 (2026-09-15), 2716/transcript^1221 (2026-10-10)
  @FR-001 @FR-004
  Scenario: An unsigned local event is accepted and upgraded when a signed copy arrives from a relay
    Given fava-events is running
    When Alice's unsigned local note "draft" arrives without relays
    And fava-events finishes processing
    Then "draft" was emitted without a signature
    And querying "draft" by id returns an unsigned event with no relays
    When relay "wss://relay-a.example" sends the signed copy of "draft"
    And fava-events finishes processing
    Then "draft" was emitted with a signature and relay "wss://relay-a.example"
    And querying "draft" by id returns a signed event with relays "wss://relay-a.example"
    And looking up "draft" via event lookup returns the live signed copy
