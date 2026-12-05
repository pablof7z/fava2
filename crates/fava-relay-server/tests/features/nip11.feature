Feature: Same-port NIP-11 relay metadata and CORS
  As a relay operator
  I want NIP-11 HTTP metadata, CORS preflight, and WebSocket upgrades served cleanly on one port

  Scenario: Configured NIP-11 metadata and CORS are served alongside WebSocket on the same port
    Given a running relay with NIP-11 info named "Personal Relay" and NIP-42 auth enabled
    When an HTTP client sends GET with Accept "application/nostr+json"
    Then the HTTP response has status 200
    And the HTTP response header "content-type" contains "application/nostr+json"
    And the HTTP response header "access-control-allow-origin" equals "*"
    And the NIP-11 JSON has name "Personal Relay" and supported NIPs "1,9,11,40,42"
    When an HTTP client sends OPTIONS
    Then the HTTP response has status 204
    And the HTTP response header "access-control-allow-origin" equals "*"
    When an HTTP client sends a plain GET
    Then the HTTP response has status 426
    When peer "alice" connects with both Upgrade websocket and Accept "application/nostr+json"
    Then peer "alice" receives an AUTH challenge over WebSocket

  Scenario: Unconfigured NIP-11 metadata returns 404 while WebSocket works normally
    Given a running default relay
    When an HTTP client sends GET with Accept "application/nostr+json"
    Then the HTTP response has status 404
    When peer "alice" connects and publishes a signed kind 1 note "ws-ok" at time 100
    Then peer "alice" receives OK true with empty message for "ws-ok"
