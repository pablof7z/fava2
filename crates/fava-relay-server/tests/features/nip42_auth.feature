Feature: Server-side NIP-42 AUTH and per-connection visibility
  As a private relay operator
  I want per-connection NIP-42 authentication challenges, kind 22242 isolation, and multi-pubkey visibility

  Scenario: Each connection receives a unique AUTH challenge and kind 22242 is never stored or broadcast
    Given a running relay with NIP-42 auth enabled
    When peer "alice" connects and receives an AUTH challenge
    And peer "bob" connects and receives an AUTH challenge
    Then peers "alice" and "bob" received distinct AUTH challenges
    When peer "bob" subscribes "all" to all kinds
    And peer "alice" authenticates with a valid NIP-42 AUTH event "auth-alice"
    Then peer "alice" receives OK true with empty message for "auth-alice"
    And peer "bob" receives no further event on subscription "all"
    And the relay store contains 0 events
    When peer "alice" submits kind 22242 event "auth-via-event" inside an EVENT frame
    Then peer "alice" receives OK false with prefix "invalid:" for "auth-via-event"
    And peer "bob" receives no further event on subscription "all"
    And the relay store contains 0 events

  Scenario: Invalid NIP-42 AUTH events are rejected and do not authenticate the connection
    Given a running relay with NIP-42 auth enabled and writes requiring auth
    When peer "alice" connects and receives an AUTH challenge
    And peer "alice" submits an AUTH event "bad-challenge" with wrong challenge
    Then peer "alice" receives OK false with prefix "invalid:" for "bad-challenge"
    When peer "alice" submits an AUTH event "bad-relay" with wrong relay URL
    Then peer "alice" receives OK false with prefix "invalid:" for "bad-relay"
    When peer "alice" submits an AUTH event "stale-auth" with timestamp 1000 seconds old
    Then peer "alice" receives OK false with prefix "invalid:" for "stale-auth"
    When peer "alice" submits an AUTH event "wrong-kind" with kind 1
    Then peer "alice" receives OK false with prefix "invalid:" for "wrong-kind"
    When peer "alice" submits an AUTH event "bad-sig" with invalid signature
    Then peer "alice" receives OK false with prefix "invalid:" for "bad-sig"
    When peer "alice" publishes a signed kind 1 note "still-unauth" at time 100
    Then peer "alice" receives OK false with prefix "auth-required:" for "still-unauth"

  Scenario: Multi-pubkey authentication distinguishes auth-required from restricted and unlocks private reads
    Given a running relay with NIP-42 auth where writes require auth for "alice" and kind 1059 reads require auth as author
    When peer "client" connects and receives an AUTH challenge
    And peer "client" publishes a signed kind 1 note "unauth-note" by "alice" at time 100
    Then peer "client" receives OK false with prefix "auth-required:" for "unauth-note"
    When peer "client" sends REQ "unauth-req" for kind 1
    Then peer "client" receives CLOSED for "unauth-req" with prefix "auth-required:"
    When peer "client" authenticates as "bob" with a valid NIP-42 AUTH event "auth-bob"
    Then peer "client" receives OK true with empty message for "auth-bob"
    When peer "client" publishes a signed kind 1 note "bob-blocked" by "bob" at time 101
    Then peer "client" receives OK false with prefix "restricted:" for "bob-blocked"
    When peer "client" authenticates as "alice" with a valid NIP-42 AUTH event "auth-alice"
    Then peer "client" receives OK true with empty message for "auth-alice"
    When peer "client" publishes a signed kind 1059 event "alice-secret" by "alice" at time 102
    Then peer "client" receives OK true with empty message for "alice-secret"
    When peer "client" subscribes "priv" to kind 1059
    Then peer "client" receives historical events "alice-secret" on subscription "priv"
    When peer "client" publishes a signed kind 1059 event "alice-secret-live" by "alice" at time 103
    Then peer "client" receives OK true with empty message for "alice-secret-live"
    And peer "client" receives event "alice-secret-live" on subscription "priv"
