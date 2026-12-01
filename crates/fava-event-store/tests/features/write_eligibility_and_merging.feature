Feature: Ephemeral write exclusion and same-ID additive merging
  fava-event-store skips ephemeral events at the write boundary as a plain cache rule while still
  applying deletions in the same change, and merges repeated copies of an event ID additively.

  # FR-002: 48275/transcript^225 (2026-10-17), 48528/transcript^63 (2026-10-19)
  @FR-002
  Scenario: Ephemeral events are skipped at the write boundary while deletions in the same change still apply
    Given a gated cache holding persisted note N by alice at time 1
    When the cache receives a change with ephemeral kind 20001 event E at time 2 and deletes N
    And all queued physical writes finish
    Then querying the cache by ID for E returns empty
    And the physical backend lacks E
    And querying the cache by ID for N returns empty

  # FR-003: 01a152e2 (2026-10-19), 48267/transcript^1500 (2026-10-23)
  @FR-003
  Scenario: Repeated copies of an event union confirmed relays and upgrade an unsigned copy
    Given a cache
    When the cache accepts an unsigned copy of note N by alice at time 10 from relay "wss://one.example"
    And the cache accepts a signed copy of note N by alice at time 10 from relay "wss://two.example"
    Then querying the cache by ID for N returns one signed event at time 10 with confirmed relays "wss://one.example,wss://two.example"
