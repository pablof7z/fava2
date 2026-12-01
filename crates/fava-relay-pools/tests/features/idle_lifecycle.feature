Feature: Demand-driven connection lifecycle and reuse across idle periods
  Looking up a relay in fava-relay-pools opens no connection by itself; connections open on
  demand, disconnect when unreferenced, keep their relay identity across idle periods, and
  caller-held relays outlive a dropped pool.

  # FR-002: 986/transcript^405 (2026-09-09), 1153/transcript^543 (2026-09-03), 49112/transcript^1741,^1750 (2026-11-03)
  @FR-002
  Scenario: Looking up a relay stays disconnected until demanded and disconnects when unreferenced
    Given a relay pool "primary"
    When pool "primary" looks up relay "wss://relay.example" as "relay"
    Then handle "relay" has connection state "Disconnected"
    And pool "primary" transport has 0 connect attempts for "wss://relay.example"
    When handle "relay" opens a kind 1 request as "req"
    Then handle "relay" reaches connection state "Connected"
    And pool "primary" transport has 1 connect attempt for "wss://relay.example"
    When request "req" is dropped
    Then handle "relay" reaches connection state "Disconnected"

  # FR-002: 49079/transcript^342,^492 (2026-11-02, 2026-11-06)
  @FR-002
  Scenario: Dropping caller handles keeps the relay known and reuses its identity after idle
    Given a relay pool "primary"
    When pool "primary" looks up relay "wss://relay.example" as "first"
    And handle "first" records its connection identity as "first_conn_id"
    And handle "first" is dropped
    Then pool "primary" relays map contains "wss://relay.example"
    And pool "primary" relay "wss://relay.example" has connection state "Disconnected"
    When a clone of pool "primary" looks up relay "wss://relay.example/" as "reused"
    Then handle "reused" matches recorded connection identity "first_conn_id"

  # FR-002: 48262/transcript^6251 (2026-10-23)
  @FR-002
  Scenario: Caller-held relays and active requests outlive a dropped pool
    Given a relay pool "primary"
    When pool "primary" looks up relay "wss://relay.example" as "relay"
    And handle "relay" opens a kind 1 request as "req"
    Then handle "relay" reaches connection state "Connected"
    When pool "primary" is dropped
    Then handle "relay" has connection state "Connected"
    When request "req" is dropped
    Then handle "relay" reaches connection state "Disconnected"
