Feature: Demand-driven connection lifecycle, multi-socket splits, and idle pruning
  Looking up a relay in fava-relay-pools opens no connection by itself; connections open on
  demand, disconnect when unreferenced, keep their relay identity across idle periods, split
  onto a second concurrent socket only when an existing relay becomes attributed to another
  account, prune redundant disconnected idle extras while keeping at least one relay per URL,
  and let caller-held relays outlive a dropped pool.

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
    Then pool "primary" relays list contains "wss://relay.example"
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

  # US2: In-place attribution splits only new work for other accounts onto a second socket
  @FR-004 @FR-005
  Scenario: In-place attribution splits only new work for other accounts onto a second concurrent socket
    Given a silent relay pool "primary"
    And a live open_requests observer on pool "primary"
    When pool "primary" looks up relay "wss://relay.example" for account "alice" as "first"
    And handle "first" opens an ungrouped kind 1 request as "alice_existing"
    Then handle "first" reaches connection state "Connected"
    And request "alice_existing" is active
    And pool "primary" transport has 1 open session for "wss://relay.example"
    When handle "first" transitions to auth state "Authenticated(bob)"
    And pool "primary" looks up relay "wss://relay.example" for account "bob" as "bob_reused"
    Then handles "first" and "bob_reused" refer to the same relay
    And pool "primary" holds 1 known relay
    And request "alice_existing" is active
    When pool "primary" looks up relay "wss://relay.example" for account "alice" as "second"
    Then handles "first" and "second" refer to different relays
    And handle "second" has auth state "Unauthenticated"
    And pool "primary" holds 2 known relays
    When pool "primary" looks up relay "wss://relay.example" for account "charlie" as "charlie_shared"
    And pool "primary" looks up relay "wss://relay.example" as "anon_shared"
    Then handles "second" and "charlie_shared" refer to the same relay
    And handles "second" and "anon_shared" refer to the same relay
    And pool "primary" holds 2 known relays
    When handle "second" opens an ungrouped kind 2 request as "alice_new"
    Then handle "second" reaches connection state "Connected"
    And request "alice_new" is active
    And handle "first" has connection state "Connected"
    And pool "primary" transport has 2 connect attempts for "wss://relay.example"
    And pool "primary" transport has 2 open sessions for "wss://relay.example"
    And the live open_requests observer reaches 2

  # US2: Redundant disconnected idle extra pruning while keeping at least one Relay per URL
  @FR-007
  Scenario: Redundant disconnected idle extra relays are pruned on lookup while keeping at least one relay
    Given a relay pool "primary"
    When pool "primary" looks up relay "wss://relay.example" for account "bob" as "first"
    And handle "first" opens an ungrouped kind 1 request as "bob_req"
    Then handle "first" reaches connection state "Connected"
    When handle "first" transitions to auth state "Authenticated(bob)"
    And pool "primary" looks up relay "wss://relay.example" for account "alice" as "second"
    And handle "second" opens an ungrouped kind 2 request as "alice_req"
    Then handle "second" reaches connection state "Connected"
    And pool "primary" holds 2 known relays
    When request "alice_req" is dropped
    Then handle "second" reaches connection state "Disconnected"
    When pool "primary" looks up relay "wss://relay.example" for account "bob" as "bob_after_prune"
    Then handles "first" and "bob_after_prune" refer to the same relay
    And pool "primary" holds 1 known relay
    When request "bob_req" is dropped
    Then handle "first" reaches connection state "Disconnected"
    And handle "first" has auth state "Unauthenticated"
    When pool "primary" looks up relay "wss://relay.example" for account "alice" as "retained"
    Then handles "first" and "retained" refer to the same relay
    And pool "primary" holds 1 known relay
