Feature: End-to-end fava-simple-groups and tts29 client interoperability
  As an application developer using fava and fava-simple-groups over WebSocketTransport
  I want full tts29 bootstrap, role promotion, metadata reads, and live group chat to work end to end

  Scenario: tts29 bootstrap and publish flow over loopback WebSocket with custom daemon CreateGroup authorizer
    Given a running NIP-29 relay allowing CreateGroup only from "daemon" with NIP-11 info and auth
    When outsider "mallory" runs SimpleGroup create_group for "tts-room" via Fava
    Then Mallory's CreateGroup publication is refused by the relay
    When daemon "daemon" runs the tts29 bootstrap for "tts-room" promoting owner "alice" and member "bob"
    Then the daemon bootstrap publications all succeed
    And Fava reads "tts-room" metadata, admins, and members signed by the relay pubkey with strictly increasing timestamps
    When "alice" edits "tts-room" metadata via SimpleGroup to be private and restricted
    Then "alice" metadata edit publication succeeds
    When "bob" authenticates via Fava, subscribes to "tts-room" kind 9 content, and publishes "hello from tts29"
    Then "bob" receives the live kind 9 message "hello from tts29"
    And outsider "mallory" publishing kind 9 to "tts-room" via Fava is refused
    And HTTP NIP-11 metadata on the relay lists NIP-29 in supported_nips
