Feature: Relay connection lifecycle and reconnect backoff
  A relay stays disconnected while merely observed, connects lazily in the background when demand
  arrives, uses one shared reconnect loop with growing backoff across failures, exposes the last
  connect error, rewrites held work on reconnect, and disconnects when the last demand leaves.

  # FR-001, FR-002: 1217/transcript^7 (2026-08-24), Codex 01a084f9 (2026-09-09), 49112/transcript^1571 (2026-11-03)
  @FR-001 @FR-002
  Scenario: A relay connects lazily on demand and disconnects when the last demand leaves
    Given a fresh relay for "wss://relay1.example"
    When a caller passively observes the relay's connection and subscriptions
    Then the relay connection state is Disconnected
    And the transport has made 0 connection attempts
    When Alice opens a request for kinds [1] and authors [alice] on the relay
    Then the relay connection state becomes Connected
    And the transport has made 1 connection attempt
    When Alice drops her request
    Then the relay connection state becomes Disconnected

  # FR-003, FR-004: 17775/transcript^312 (2026-08-15), 48804/transcript^518 (2026-10-28), 49112/transcript^1571 (2026-11-03)
  @FR-003 @FR-004
  Scenario: Multiple waiting demands share one global reconnect loop with growing backoff
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice sends note "first" on the relay
    And Bob sends note "second" on the relay
    And the next connection attempt fails
    Then the relay connection state becomes Retrying
    And the relay connect error is "connection refused"
    And the transport has made 1 connection attempt
    When 199 milliseconds elapse
    Then the transport has made 1 connection attempt
    When 1 millisecond elapses
    And the next connection attempt fails
    Then the relay connection state is Retrying
    And the relay connect error is "connection refused"
    And the transport has made 2 connection attempts
    When 399 milliseconds elapse
    Then the transport has made 2 connection attempts
    When 1 millisecond elapses
    And the next connection attempt succeeds
    Then the relay connection state becomes Connected
    And the relay connect error is cleared
    And the transport has made 3 connection attempts

  # FR-005: 17736/transcript^41869 (2026-08-15), 794/transcript^2935 (2026-09-10)
  @FR-005
  Scenario: Reconnecting rewrites held requests and unanswered sends
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice opens a request for kinds [1] and authors [alice] on the relay
    And Bob sends note "retry-me" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT and REQ after debounce
    Then the transport has recorded 1 REQ and 1 EVENT
    When the relay drops the active connection
    And 100 milliseconds elapse
    And the next connection attempt succeeds
    And the relay writes the queued EVENT and REQ immediately
    Then the transport has recorded 2 REQs with the same subscription ID and 2 EVENTs

  # FR-020: 2026-12-03 user wake-check request (020-websocket-liveness-recovery)
  @FR-020
  Scenario: check_connection probes Connected, cancels Retrying backoff and resets failures, and ignores Disconnected
    Given a fresh stepped relay for "wss://relay1.example"
    When check_connection is called on the relay
    Then the relay connection state is Disconnected
    And the transport has made 0 connection attempts
    When Alice opens a request for kinds [1] and authors [alice] on the relay
    And the next connection attempt fails
    Then the relay connection state becomes Retrying
    When 200 milliseconds elapse
    And the next connection attempt fails
    Then the relay connection state is Retrying
    And the transport has made 2 connection attempts
    When check_connection is called on the relay
    And the next connection attempt fails
    Then the relay connection state is Retrying
    And the transport has made 3 connection attempts
    When 199 milliseconds elapse
    Then the transport has made 3 connection attempts
    When 1 millisecond elapses
    And the next connection attempt succeeds
    Then the relay connection state becomes Connected
    When check_connection is called on the relay
    Then the transport has received 1 liveness check
