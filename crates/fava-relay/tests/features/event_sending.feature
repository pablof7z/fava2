Feature: Event sending and factual OK handling
  Sending an event connects on demand, resolves with the relay's verbatim OK true or OK false
  message, re-emits accepted events to fava-events, never retries a refused event, allows
  concurrent sends of the same event, and disconnects when no demand remains.

  # FR-015: 9060/transcript^47 (2026-08-17), 794/transcript^2935 (2026-09-10)
  @FR-015
  Scenario: Accepted send resolves with the relay's verbatim OK message, re-emits the event, and disconnects when idle
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice sends note "hello nostr" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT immediately
    And the relay replies OK true with message "stored: ok" for Alice's event
    Then Alice's send resolves to Accepted with message "stored: ok"
    And the event sink has received "hello nostr" from "wss://relay1.example"
    And the relay connection state becomes Disconnected

  # FR-015: 9060/transcript^47 (2026-08-17), 794/transcript^2935 (2026-09-10)
  @FR-015
  Scenario: Refused send resolves with the relay's verbatim OK false message without retrying or re-emitting
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice sends note "nope" on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT immediately
    And the relay replies OK false with message "blocked: spam" for Alice's event
    Then Alice's send resolves to Refused with message "blocked: spam"
    And the event sink has received 0 events
    And the transport has recorded 0 REQs and 1 EVENT

  # FR-016: 1220/transcript^922 (2026-08-31), Codex 01a084f9 (2026-09-10)
  @FR-016
  Scenario: Concurrent sends of the same event are both accepted and both resolve
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice sends note "shared-event" twice concurrently on the relay
    And the next connection attempt succeeds
    And the relay writes the queued EVENT immediately
    And the relay replies OK true with message "saved" for Alice's event
    Then both of Alice's sends resolve to Accepted with message "saved"
