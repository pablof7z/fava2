Feature: NIP-11 relay document fetching over HTTP
  fava-transport-websocket fetches a relay's NIP-11 metadata document as a single HTTP GET request
  with Accept: application/nostr+json, mapping 404 to None and non-success or malformed bodies to
  a transport error.

  # FR-006, FR-009: 16492/transcript^103 (2026-07-13), 1220/transcript^10703 (2026-09-02), 140/transcript^830 (2026-09-24), blossom.md L58 (2026-11-30)
  @FR-006 @FR-009
  Scenario: Fetching a NIP-11 document sends Accept application/nostr+json and preserves arbitrary JSON fields
    Given a loopback HTTP server replying with status 200 and body '{"name":"Fixture Relay","custom_field":42}'
    When WebSocketTransport fetches the NIP-11 document for that relay
    Then the HTTP server received a GET request with Accept "application/nostr+json"
    And the NIP-11 fetch returned JSON with "name" equal to "Fixture Relay"
    And the NIP-11 fetch returned JSON with "custom_field" equal to 42

  # FR-010: 794/transcript^2969 (2026-09-10)
  @FR-010
  Scenario: HTTP 404 means the relay serves no NIP-11 document
    Given a loopback HTTP server replying with status 404 and body ''
    When WebSocketTransport fetches the NIP-11 document for that relay
    Then the HTTP server received a GET request with Accept "application/nostr+json"
    And the NIP-11 fetch returned None

  # FR-010: 794/transcript^2969 (2026-09-10)
  @FR-010
  Scenario: Non-404 HTTP error status returns a transport error
    Given a loopback HTTP server replying with status 500 and body 'internal error'
    When WebSocketTransport fetches the NIP-11 document for that relay
    Then the NIP-11 fetch failed with a transport error containing "500"

  # FR-010: docs/specs/relays.md A23
  @FR-010
  Scenario: Invalid JSON body on HTTP 200 returns a transport error
    Given a loopback HTTP server replying with status 200 and body '<html>captive portal</html>'
    When WebSocketTransport fetches the NIP-11 document for that relay
    Then the NIP-11 fetch failed with a transport error
