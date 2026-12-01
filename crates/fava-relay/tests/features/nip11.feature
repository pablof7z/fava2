Feature: NIP-11 relay document lazy fetch and refresh on connect
  A relay's NIP-11 document is fetched lazily over HTTP on first read without opening a WebSocket,
  cached for other observers, refreshed whenever a connection opens, and preserved if a later
  refresh fails.

  # FR-017: 16492/transcript^9 & ^103 (2026-07-13), 794/transcript^3192 (2026-09-10), 1189/transcript^787 (2026-09-15)
  @FR-017
  Scenario: NIP-11 fetches lazily over HTTP without opening a WebSocket and caches for other observers
    Given a fresh stepped relay for "wss://relay1.example"
    When a caller reads nip11 on the relay
    Then nip11 is initially loading
    And the relay connection state is Disconnected
    And the transport has made 0 connection attempts
    When the transport answers the NIP-11 fetch with name "Relay One" and self key for alice
    Then nip11 resolves to a document named "Relay One" with self key for alice
    When a second caller reads nip11 on the relay
    Then the second nip11 view immediately sees a document named "Relay One"
    And the transport has made 0 connection attempts

  # FR-018: 16492/transcript^9 (2026-07-13), relays.md A17
  @FR-018
  Scenario: NIP-11 refreshes on connection open and keeps the previous document if a refresh fails
    Given a fresh stepped relay for "wss://relay1.example"
    When a caller reads nip11 on the relay
    And the transport answers the NIP-11 fetch with name "Version 1"
    Then nip11 resolves to a document named "Version 1"
    When Alice opens a request for kinds [1] and authors [alice] on the relay
    And the next connection attempt succeeds
    And the transport answers the NIP-11 fetch with name "Version 2"
    Then nip11 resolves to a document named "Version 2"
    When the relay drops the active connection
    And 100 milliseconds elapse
    And the next connection attempt succeeds
    And the transport fails the NIP-11 fetch with "timeout"
    Then nip11 still holds the document named "Version 2"

  # FR-017: 794/transcript^2969 (2026-09-10)
  @FR-017
  Scenario: A relay serving no NIP-11 document reports an explicit error
    Given a fresh stepped relay for "wss://relay1.example"
    When a caller reads nip11 on the relay
    And the transport answers the NIP-11 fetch with no document
    Then nip11 resolves to error "relay serves no NIP-11 document"
