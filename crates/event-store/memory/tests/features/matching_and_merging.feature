Feature: NIP-01 filter matching, per-filter limits, and additive same-ID relay merging
  MemoryStoreBackend::read evaluates NIP-01 filters selecting the newest limit matches per filter,
  and repeated writes of the same event ID merge confirmed relays and upgrade signatures.

  # FR-004: 10871/transcript^21 (2026-07-12), 794/transcript^8036 (2026-09-11), 48858/transcript^452 (2026-10-28)
  @FR-004
  Scenario: Reading honors NIP-01 filters, per-filter newest limits, and multi-filter union
    Given a memory backend with capacity 16
    When the backend writes note N1 by alice at time 1 tagged "t" = "nostr"
    And the backend writes note N2 by alice at time 2 tagged "t" = "nostr"
    And the backend writes note N3 by alice at time 3 tagged "t" = "nostr"
    And the backend writes note N4 by bob at time 4 tagged "t" = "rust"
    And the backend writes profile P1 by bob at time 5
    Then reading notes by alice tagged "t" = "nostr" from time 1 to 3 with limit 2 returns set N3, N2
    And reading with limit 0 returns empty
    And reading the union of kind 0 and note N1 by ID returns set P1, N1

  # FR-005, FR-007: 01a152e2 L46 (2026-10-19), docs/specs/event-store.md L771
  @FR-005 @FR-007
  Scenario: Repeated writes of the same event ID merge confirmed relays and upgrade an unsigned copy
    Given a memory backend with capacity 8
    When the backend writes an unsigned copy of note N by alice at time 10 from relay "wss://one.example"
    And the backend writes a signed copy of note N by alice at time 10 from relay "wss://two.example"
    Then reading by ID for N returns one signed event at time 10 with relays "wss://one.example, wss://two.example"
    And the backend count is 1
