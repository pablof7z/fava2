Feature: NIP-01 relay protocol conformance
  As a developer assembling a Nostr relay from fava-relay-server over fava-event-store
  I want full NIP-01, NIP-09, NIP-40, and ephemeral semantics with gap-free subscriptions and clean shutdown

  Scenario: Valid regular event is verified, stored, acknowledged, delivered live, and deduplicated
    Given a running default relay
    And peer "bob" connects and subscribes "sub1" to kind 1
    When peer "alice" connects and publishes a signed kind 1 note "hello" at time 100
    Then peer "alice" receives OK true with empty message for "hello"
    And peer "bob" receives event "hello" on subscription "sub1"
    When peer "alice" republishes event "hello"
    Then peer "alice" receives OK true with prefix "duplicate:" for "hello"
    And peer "bob" receives no further event on subscription "sub1"

  Scenario: Invalid events are rejected without storing or broadcasting
    Given a running default relay
    And peer "bob" connects and subscribes "sub1" to kind 1
    When peer "alice" connects and submits an unsigned kind 1 note "unsigned" at time 100
    Then peer "alice" receives OK false with prefix "invalid:" for "unsigned"
    When peer "alice" submits a bad-signature kind 1 note "badsig" at time 101
    Then peer "alice" receives OK false with prefix "invalid:" for "badsig"
    When peer "alice" submits a tampered-id kind 1 note "badid" at time 102
    Then peer "alice" receives OK false with prefix "invalid:" for "badid"
    And peer "bob" receives no further event on subscription "sub1"
    And the relay store contains 0 events

  Scenario: Replaceable and addressable superseding hard-deletes old versions
    Given a running default relay
    When peer "alice" connects and publishes a signed kind 0 profile "p1" at time 100
    Then peer "alice" receives OK true with empty message for "p1"
    When peer "alice" publishes a signed kind 0 profile "p2" at time 200
    Then peer "alice" receives OK true with empty message for "p2"
    When peer "alice" republishes event "p2"
    Then peer "alice" receives OK true with prefix "duplicate:" for "p2"
    When peer "alice" publishes a signed kind 0 profile "p0" at time 50
    Then peer "alice" receives OK false with prefix "invalid:" for "p0"
    When peer "bob" connects and queries by id for "p1"
    Then peer "bob" receives historical events ""
    When peer "bob" queries kind 0 with limit 1
    Then peer "bob" receives historical events "p2"
    When peer "alice" publishes a signed kind 30023 article "a1" with d-tag "post" at time 100
    And peer "alice" publishes a signed kind 30023 article "a2" with d-tag "post" at time 200
    Then peer "alice" receives OK true with empty message for "a1"
    And peer "alice" receives OK true with empty message for "a2"
    When peer "bob" queries by id for "a1"
    Then peer "bob" receives historical events ""
    When peer "bob" queries kind 30023 with limit 1
    Then peer "bob" receives historical events "a2"

  Scenario: NIP-09 e-tag and a-tag deletions hard-delete author targets and block re-submission
    Given a running default relay
    When peer "alice" connects and publishes a signed kind 1 note "note1" at time 100
    And peer "alice" publishes a signed kind 0 profile "prof1" at time 100
    Then peer "alice" receives OK true with empty message for "note1"
    And peer "alice" receives OK true with empty message for "prof1"
    When peer "mallory" connects and publishes a kind 5 deletion "bad-del" targeting event "note1" at time 150
    Then peer "mallory" receives OK true with empty message for "bad-del"
    When peer "bob" connects and queries by id for "note1"
    Then peer "bob" receives historical events "note1"
    When peer "alice" publishes a kind 5 deletion "del-note" targeting event "note1" at time 200
    And peer "alice" publishes a kind 5 deletion "del-prof" targeting alice kind 0 coordinate at time 200
    Then peer "alice" receives OK true with empty message for "del-note"
    And peer "alice" receives OK true with empty message for "del-prof"
    When peer "bob" queries by id for "note1"
    Then peer "bob" receives historical events ""
    When peer "bob" queries by id for "prof1"
    Then peer "bob" receives historical events ""
    When peer "alice" republishes event "note1"
    Then peer "alice" receives OK false with prefix "blocked:" for "note1"
    When peer "alice" republishes event "prof1"
    Then peer "alice" receives OK false with prefix "blocked:" for "prof1"

  Scenario: NIP-40 expiration rejects expired submissions and excludes expired stored rows before limit
    Given a running relay seeded with an expired note "old-exp" at time 500 and live notes "live1" at time 300 and "live2" at time 200
    When peer "alice" connects and publishes an already-expired kind 1 note "expired-now" at time 100
    Then peer "alice" receives OK false with prefix "invalid:" for "expired-now"
    When peer "bob" connects and queries kind 1 with limit 2
    Then peer "bob" receives historical events "live1,live2"

  Scenario: Ephemeral events are delivered live without persisting to storage
    Given a running default relay
    And peer "bob" connects and subscribes "ephem" to kind 20001
    When peer "alice" connects and publishes a signed kind 20001 event "ping" at time 100
    Then peer "alice" receives OK true with empty message for "ping"
    And peer "bob" receives event "ping" on subscription "ephem"
    And the relay store contains 0 events

  Scenario: Historical ordering, limit 0, mixed limit 0, subscription replacement, and CLOSE
    Given a running default relay
    When peer "alice" connects and publishes a signed kind 1 note "n1" at time 100
    And peer "alice" publishes a signed kind 1 note "n2" at time 200
    And peer "alice" publishes a signed kind 1 note "n3" at time 300
    And peer "alice" publishes a signed kind 7 reaction "r1" at time 250
    Then peer "alice" receives OK true with empty message for "n1"
    And peer "alice" receives OK true with empty message for "n2"
    And peer "alice" receives OK true with empty message for "n3"
    And peer "alice" receives OK true with empty message for "r1"
    When peer "bob" connects and queries kind 1 with limit 2
    Then peer "bob" receives historical events "n3,n2"
    When peer "bob" subscribes "live-only" to kind 1 with limit 0
    Then peer "bob" receives empty history before EOSE on "live-only"
    When peer "alice" publishes a signed kind 1 note "n4" at time 400
    Then peer "alice" receives OK true with empty message for "n4"
    And peer "bob" receives event "n4" on subscription "live-only"
    When peer "bob" opens mixed subscription "mixed" with kind 1 limit 0 and kind 7 limit 5
    Then peer "bob" receives historical events "r1" on subscription "mixed"
    When peer "alice" publishes a signed kind 1 note "n5" at time 500
    Then peer "alice" receives OK true with empty message for "n5"
    And peer "bob" receives event "n5" on subscription "mixed"
    When peer "bob" replaces subscription "mixed" with kind 7 only
    Then peer "bob" receives historical events "r1" on subscription "mixed"
    When peer "alice" publishes a signed kind 1 note "n6" at time 600
    Then peer "alice" receives OK true with empty message for "n6"
    And peer "bob" receives no further event on subscription "mixed"
    When peer "bob" closes subscription "mixed"
    And peer "alice" publishes a signed kind 7 reaction "r2" at time 650
    Then peer "alice" receives OK true with empty message for "r2"
    And peer "bob" receives no further event on subscription "mixed"

  Scenario: Gap-free backfill delivers events that arrive while storage query is in flight
    Given a running relay with a gated read store holding kind 1 note "stored1" at time 100
    When peer "bob" connects and starts subscribing "gap" to kind 1 while reads are gated
    And peer "alice" connects and publishes a signed kind 1 note "live-during-backfill" at time 200
    And the read gate is released
    Then peer "bob" receives "stored1" before EOSE and "live-during-backfill" after EOSE on "gap" without duplicates

  Scenario: Malformed frames return NOTICE or CLOSED without breaking the connection
    Given a running default relay
    And peer "alice" connects
    When peer "alice" sends raw frame 'not valid json'
    Then peer "alice" receives a NOTICE
    When peer "alice" sends raw frame '["UNKNOWN","x"]'
    Then peer "alice" receives a NOTICE
    When peer "alice" sends raw frame '["REQ","badsub",{"#invalid":["x"]}]'
    Then peer "alice" receives CLOSED for "badsub" with prefix "invalid:"
    When peer "alice" publishes a signed kind 1 note "still-alive" at time 100
    Then peer "alice" receives OK true with empty message for "still-alive"

  Scenario: Storage read errors return OK false error and CLOSED error
    Given a running relay backed by a failing store
    When peer "alice" connects and publishes a signed kind 1 note "fail-write" at time 100
    Then peer "alice" receives OK false with prefix "error:" for "fail-write"
    When peer "alice" sends REQ "fail-sub" for kind 1
    Then peer "alice" receives CLOSED for "fail-sub" with prefix "error:"

  Scenario: Graceful shutdown flushes queued background writes to the physical backend
    Given a running relay with a delayed-write store
    When peer "alice" connects and publishes a signed kind 1 note "flushed-note" at time 100
    Then peer "alice" receives OK true with empty message for "flushed-note"
    When the relay shuts down gracefully
    Then the physical backend holds event "flushed-note"
