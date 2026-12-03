Feature: Live pool introspection without creating demand
  fava-relay-pools exposes a live list of known relays and a live pool-wide open_requests
  count without creating relays or opening connections when read.

  # FR-004: 48790/transcript^222 (2026-10-28), 48789/transcript^1249 (2026-10-28), 49079/transcript^342,^492 (2026-11-02, 2026-11-06)
  @FR-004
  Scenario: relays() updates live on creation, ignores repeat lookups and passive reads, and opens no connection
    Given a relay pool "primary"
    And a live relays observer on pool "primary"
    Then the live relays observer starts empty
    When pool "primary" looks up relay "wss://a.example" as "first"
    Then the live relays observer publishes an update containing "wss://a.example"
    When the live relays observer records its revision
    And a clone of pool "primary" looks up relay "wss://a.example/" as "again"
    And pool "primary" relays list is snapshotted
    Then the live relays observer revision is unchanged
    And pool "primary" transport has 0 connect attempts for "wss://a.example"

  # FR-004: 49112/transcript^1571,^1695,^1741,^1750 (2026-11-03)
  @FR-004
  Scenario: Pool introspection reports connection states across known relays
    Given a relay pool "primary"
    And relay "wss://offline.example" is offline on pool "primary"
    When pool "primary" looks up relay "wss://online.example" as "online"
    And pool "primary" looks up relay "wss://offline.example" as "offline"
    And pool "primary" looks up relay "wss://idle.example" as "idle"
    And handle "online" opens a kind 1 request as "online_req"
    And handle "offline" opens a kind 1 request as "offline_req"
    Then handle "online" reaches connection state "Connected"
    And handle "offline" reaches connection state "Retrying"
    And pool "primary" holds 3 known relays
    And pool "primary" relay "wss://online.example" has connection state "Connected"
    And pool "primary" relay "wss://offline.example" has connection state "Retrying"
    And pool "primary" relay "wss://idle.example" has connection state "Disconnected"

  # FR-005: 49079/transcript^342,^492 (2026-11-02, 2026-11-06)
  @FR-005
  Scenario: open_requests() sums wire REQs across existing and later relays and returns to zero on drop
    Given a silent relay pool "primary"
    And a live open_requests observer on pool "primary"
    Then the live open_requests observer reports 0
    And pool "primary" holds 0 known relays
    When pool "primary" looks up relay "wss://a.example" as "a"
    And pool "primary" looks up relay "wss://b.example" as "b"
    And handle "a" opens an ungrouped kind 1 request as "req_a1"
    And handle "a" opens an ungrouped kind 2 request as "req_a2"
    And handle "b" opens an ungrouped kind 1 request as "req_b1"
    Then the live open_requests observer reports 3
    When request "req_a1" is dropped
    And request "req_b1" is dropped
    And request "req_a2" is dropped
    Then the live open_requests observer reaches 0

  # FR-007: 2026-12-03 user wake-check request (020-websocket-liveness-recovery)
  @FR-007
  Scenario: check_connections probes every Connected pooled relay without creating relays or demand
    Given a silent relay pool "primary"
    When pool "primary" looks up relay "wss://online.example" for account "alice" as "online_1"
    And handle "online_1" opens an ungrouped kind 1 request as "req_1"
    Then handle "online_1" reaches connection state "Connected"
    When handle "online_1" transitions to auth state "Authenticated(alice)"
    And pool "primary" looks up relay "wss://online.example" for account "bob" as "online_2"
    And handle "online_2" opens an ungrouped kind 2 request as "req_2"
    Then handle "online_2" reaches connection state "Connected"
    When pool "primary" looks up relay "wss://idle.example" as "idle"
    And pool "primary" calls check_connections
    Then pool "primary" transport has 2 liveness checks for "wss://online.example"
    And pool "primary" transport has 0 connect attempts for "wss://idle.example"
    And pool "primary" holds 3 known relays
