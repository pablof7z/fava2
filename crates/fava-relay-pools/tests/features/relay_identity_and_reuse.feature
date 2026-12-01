Feature: Shared relay identity, canonical URL reuse, and pool configuration
  fava-relay-pools owns one shared Relay per canonical RelayUrl across pool clones, applies
  setup-time req_debounce to every created relay, and enforces no global relay caps or
  local-address filtering.

  # FR-001: 986/transcript^1387 (2026-09-09), 019ff067 (2026-08-12), 48995/transcript^94,^118 (2026-11-02)
  @FR-001
  Scenario: Canonical-equivalent URLs share one relay across lookups and pool clones
    Given a relay pool "primary"
    When pool "primary" looks up relay "wss://relay.example" as "first"
    And pool "primary" looks up relay "wss://relay.example/" as "with_slash"
    And a clone of pool "primary" looks up relay "wss://RELAY.EXAMPLE/" as "upper_clone"
    Then handles "first" and "with_slash" refer to the same relay
    And handles "first" and "upper_clone" refer to the same relay
    And pool "primary" holds 1 known relay

  # FR-001: 48262/transcript^6251 (2026-10-23), 1189/transcript^591 (2026-09-15)
  @FR-001
  Scenario: Distinct URLs and distinct pools produce distinct relay identities
    Given a relay pool "first_pool"
    And a relay pool "second_pool"
    When pool "first_pool" looks up relay "wss://a.example" as "a_first"
    And pool "first_pool" looks up relay "wss://b.example" as "b_first"
    And pool "second_pool" looks up relay "wss://a.example" as "a_second"
    Then handles "a_first" and "b_first" refer to different relays
    And handles "a_first" and "a_second" refer to different relays

  # FR-003: 50706/transcript^11,^247,^1158,^1237 (2026-11-04)
  @FR-003
  Scenario: Setup-time req_debounce applies to every relay created by the pool
    Given a relay pool "slow" with req_debounce 60000 ms
    And a relay pool "fast" with req_debounce 0 ms
    When pool "slow" looks up relay "wss://relay.example" as "slow_relay"
    And pool "fast" looks up relay "wss://relay.example" as "fast_relay"
    And handle "slow_relay" opens an ungrouped kind 1 request as "slow_req"
    And handle "fast_relay" opens an ungrouped kind 1 request as "fast_req"
    And 25 milliseconds elapse
    Then pool "slow" transport has written 0 REQ messages
    And pool "fast" transport has written 1 REQ message

  # FR-006: 034e23e7 (2026-09-02), 7ec41cf4 (2026-09-24)
  @FR-006
  Scenario: Local relay URLs are accepted without filtering and the pool imposes no cap
    Given a relay pool "primary"
    When pool "primary" looks up relay "ws://127.0.0.1:7777" as "loopback"
    And pool "primary" looks up relay "ws://localhost:8080" as "localhost"
    And pool "primary" looks up 25 distinct remote relays
    Then pool "primary" holds 27 known relays
    And pool "primary" relays map contains "ws://127.0.0.1:7777"
    And pool "primary" relays map contains "ws://localhost:8080"
