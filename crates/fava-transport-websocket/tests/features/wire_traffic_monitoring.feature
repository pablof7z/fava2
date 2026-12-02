Feature: Runtime raw wire-traffic monitoring on a live socket
  fava-transport-websocket supports attaching and detaching an on_traffic callback at runtime on an
  already-open WebSocket connection, delivering raw wire observations serialized in exact local
  order before decoding with zero buffered history.

  # FR-007, FR-008: 50701/transcript^112, ^286, ^437, ^491, ^559, ^731, ^749 (2026-11-04)
  @FR-007 @FR-008
  Scenario: Attaching on_traffic observes subsequent raw frames in exact order without buffering prior traffic
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    And the client writes a CLOSE for subscription "before"
    And the relay sends the raw text frame '["EOSE","before"]'
    Then the incoming stream yields an EOSE for subscription "before"
    When the client attaches a traffic callback
    And the client writes a CLOSE for subscription "monitored"
    And the relay sends the raw text frame ' ["UNKNOWN", "raw"] '
    And the relay sends the raw text frame 'not json'
    And the relay sends the raw text frame '["EOSE","monitored"]'
    Then the incoming stream yields an EOSE for subscription "monitored"
    And every recorded traffic callback carried the relay URL
    And the recorded traffic observations in exact order are
      | send | ["CLOSE","monitored"] |
      | sent |                       |
      | read | ' ["UNKNOWN", "raw"] ' |
      | read | not json              |
      | read | ["EOSE","monitored"]  |

  # FR-007, FR-008: 50701/transcript^286, ^437, ^491, ^559, ^731 (2026-11-04)
  @FR-007 @FR-008
  Scenario: Detaching and re-attaching on_traffic keeps the same socket open and skips detached frames
    Given a loopback WebSocket relay server on 127.0.0.1
    When WebSocketTransport connects to the relay
    And the client attaches a traffic callback
    And the client writes a CLOSE for subscription "first"
    And the relay sends the raw text frame '["EOSE","first"]'
    Then the incoming stream yields an EOSE for subscription "first"
    When the client detaches the traffic callback
    And the client writes a CLOSE for subscription "quiet"
    And the relay sends the raw text frame '["EOSE","quiet"]'
    Then the incoming stream yields an EOSE for subscription "quiet"
    When the client attaches a traffic callback
    And the client writes a CLOSE for subscription "resumed"
    And the relay sends the raw text frame '["EOSE","resumed"]'
    Then the incoming stream yields an EOSE for subscription "resumed"
    And the relay received all frames on a single connection
    And the recorded traffic observations in exact order are
      | send | ["CLOSE","first"]   |
      | sent |                     |
      | read | ["EOSE","first"]    |
      | send | ["CLOSE","resumed"] |
      | sent |                     |
      | read | ["EOSE","resumed"]  |
