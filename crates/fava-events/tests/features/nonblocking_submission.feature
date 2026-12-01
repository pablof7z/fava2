Feature: Nonblocking submission and post-processing continuation
  fava-events accepts arrivals without blocking callers on cache I/O and runs EventInput::record
  continuations after on_change with Some(event) when kept or None when rejected.

  # FR-011: 01a14f98 L293 (2026-10-19), 48262/transcript^1200 (2026-10-21)
  @FR-011
  Scenario: Submitting an event returns before blocked cache work completes
    Given fava-events is running behind a gated cache
    When Alice's kind 0 event "blocked-profile" at timestamp 10 is submitted via accept
    Then accept returned before the cache gate was released
    When the cache gate is released
    And fava-events finishes processing
    Then "blocked-profile" was emitted and is queryable by id

  # FR-011: 48909/transcript^2327 (2026-11-02)
  @FR-011
  Scenario: An input continuation receives the verified event after on_change or nothing when rejected
    Given fava-events is running
    When Alice's valid note "recorded-good" is submitted through input record from relay "wss://relay-a.example" with a continuation
    Then the continuation for "recorded-good" received the verified event after on_change emitted it
    When Alice's forged note "recorded-bad" is submitted through input record from relay "wss://relay-a.example" with a continuation
    Then the continuation for "recorded-bad" received nothing and on_change emitted nothing for it
