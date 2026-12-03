Feature: WebSocket relay transport framing and lifecycle
  fava-transport-websocket opens real WebSocket connections (including 127.0.0.1 loopback relays),
  encodes ClientMessage frames and decodes RelayMessage frames in one pass without verifying event
  signatures, skips unreadable or unhandled frames on the same socket, and tears down cleanly on
  peer or local close.

  # FR-001, FR-002, FR-003, FR-006: cf8ca4ba (2026-08-19), 1939/transcript^15, 1220/transcript^97 (2026-08-31), 164/transcript^3522 (2026-09-14), 140/transcript^830 (2026-09-24), 5/transcript^3492 (2026-10-07)
  @FR-001 @FR-002 @FR-003 @FR-006
  Scenario: Connecting to a loopback relay and exchanging typed NIP-01 frames without signature verification
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting succeeds
    When the client writes a REQ for subscription "sub-1" and kind 1
    And the client writes a CLOSE for subscription "sub-1"
    Then the relay receives the text frames
      | ["REQ","sub-1",{"kinds":[1]}] |
      | ["CLOSE","sub-1"]             |
    When the relay sends an EVENT for subscription "sub-1" with an invalid signature and content "unverified payload"
    And the relay sends the raw text frame '["AUTH","challenge-123"]'
    And the relay sends the raw text frame '["NOTICE","welcome to relay"]'
    And the relay sends the raw text frame '["EOSE","sub-1"]'
    Then the incoming stream yields an EVENT for subscription "sub-1" with content "unverified payload"
    And the incoming stream yields an AUTH challenge "challenge-123"
    And the incoming stream yields a NOTICE "welcome to relay"
    And the incoming stream yields an EOSE for subscription "sub-1"

  # FR-002, FR-004: 5/transcript^3492 (2026-10-07)
  @FR-002 @FR-004
  Scenario: Unreadable text and unhandled frames are skipped without ending the session
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting succeeds
    When the relay sends the raw text frame 'not valid json'
    And the relay sends the raw text frame '["UNKNOWN","ignored"]'
    And the relay sends the raw text frame '["NOTICE","still alive"]'
    And the relay sends the raw text frame '["EOSE","sub-alive"]'
    Then the incoming stream yields a NOTICE "still alive"
    And the incoming stream yields an EOSE for subscription "sub-alive"

  # FR-005: docs/specs/relays.md A23, 1220/transcript^2558 (2026-08-31)
  @FR-005
  Scenario: Peer WebSocket close surfaces a transport error and stops subsequent operations
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting succeeds
    When the relay sends a WebSocket close frame with reason "going away"
    Then the incoming stream yields an error containing "going away"
    And writing a CLOSE for subscription "after-close" fails with a transport error
    And attaching a traffic callback fails with a transport error

  # FR-005: docs/specs/relays.md A23
  @FR-005
  Scenario: Local close ends the socket session cleanly
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting succeeds
    When the client closes the connection
    Then the relay observes the WebSocket disconnect
    And writing a CLOSE for subscription "after-local-close" fails with a transport error
    And attaching a traffic callback fails with a transport error

  # FR-001, FR-006: 140/transcript^830 (2026-09-24)
  @FR-001 @FR-006
  Scenario: Connecting to an unreachable loopback port returns a transport error
    Given an unreachable loopback relay address on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting fails with a transport error

  # FR-011, FR-012: 2026-12-03 user confirmation & wake-check request (020-websocket-liveness-recovery)
  @FR-011 @FR-012
  Scenario: check_liveness sends an immediate WebSocket Ping without reporting control frames to on_traffic
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    Then connecting succeeds
    When the client attaches a traffic callback
    And the client calls check_liveness on the connection
    Then the relay receives a WebSocket Ping and answers Pong
    When the relay sends the raw text frame '["EOSE","after-ping"]'
    Then the incoming stream yields an EOSE for subscription "after-ping"
    And the recorded traffic observations in exact order are
      | read | ["EOSE","after-ping"] |
