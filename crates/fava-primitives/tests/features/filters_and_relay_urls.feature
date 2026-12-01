Feature: Filter matching, NIP-01 serialization, and RelayUrl normalization
  FilterSnapshot matches events on plain numeric kinds, hex authors, time bounds, and single-letter
  tags, serializes to NIP-01 JSON, treats an empty author set as matching nothing, and RelayUrl
  normalizes WebSocket relay addresses into one canonical key.

  # FR-007: 48909/transcript^1802 (2026-11-02), 48999/transcript^112 (2026-11-02), docs/specs/primitives.md L68-70 (2026-11-04)
  @FR-007
  Scenario: Matching an event against numeric kinds, hex authors, time bounds, and hashtags
    Given an unsigned event of kind 1 by alice at creation time 1500 with content "hi" and tag '["t", "nostr"]'
    When matched against a filter with kinds "1,6", author alice, hashtag "nostr", since 1000, until 2000, and limit 0
    Then the filter matches directly and via PreparedEvent
    And serializing the filter produces NIP-01 JSON with hex author alice, kinds "1,6", and hashtag "nostr"
    When matched against a filter with kind 7
    Then the filter does not match directly or via PreparedEvent
    When matched against a filter with author bob
    Then the filter does not match directly or via PreparedEvent
    When matched against a filter with since 1501
    Then the filter does not match directly or via PreparedEvent

  # FR-007: 17541/transcript^10934 (2026-08-12), docs/specs/primitives.md A19 (2026-09-06 / 2026-11-02)
  @FR-007
  Scenario: An empty author set matches no events instead of acting as an unrestricted wildcard
    Given an unsigned event of kind 1 by alice at creation time 1500 with content "hi" and tag '["t", "nostr"]'
    When matched against a filter with kind 1 and an empty authors list
    Then the filter reports matches_nothing
    And the filter does not match directly or via PreparedEvent

  # FR-009: 019ff067 (2026-08-12)
  @FR-009
  Scenario: RelayUrl normalizes equivalent WebSocket URLs and rejects non-WebSocket schemes
    When the relay URLs are parsed
      | wss://relay.example       |
      | WSS://Relay.Example:443/  |
      | wss://relay.example/      |
    Then all parsed relay URLs compare equal and deduplicate to 1 unique relay
    When "https://relay.example" is parsed as a relay URL
    Then relay URL parsing fails
    When "ws://127.0.0.1:7777" is parsed as a relay URL
    Then relay URL parsing succeeds
