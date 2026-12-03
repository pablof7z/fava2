Feature: Kind 10063 media server lists
  fava-blossom edits BUD-03 kind 10063 server lists via fava-nip51 and EventBuilderExt, preserves unrelated
  tags and content, publishes through fava's single publish door, and reads reactive updates from
  relays.

  # FR-001: 49293/transcript^20 (2026-11-30), 19589/transcript^549 (2026-08-19)
  @FR-001
  Scenario: Editing a kind 10063 server list preserves unrelated tags and content
    Given an existing event by alice with content "keep-content", unrelated tag '["x", "keep"]', and server "https://a.example"
    When a server list starts from that event
    And the server list adds "https://b.example"
    And the server list removes "https://a.example"
    And the server list is finalized for alice
    Then the finalized server list event has kind 10063
    And the finalized server list servers are
      | https://b.example |
    And the finalized server list event keeps content "keep-content" and tag '["x", "keep"]'

  # FR-001: 49293/transcript^20 (2026-11-30)
  @FR-001
  Scenario: Reactive live server list updates on newer kind 10063 events and closes on drop
    Given a fava instance connected to mock relay "wss://relay.example"
    When a live blossom server list is opened for alice
    And the relay delivers a kind 10063 event for alice at 100 with servers
      | https://one.example |
    Then the live blossom server list shows
      | https://one.example |
    When the relay delivers a kind 10063 event for alice at 200 with servers
      | https://one.example |
      | https://two.example |
    Then the live blossom server list shows
      | https://one.example |
      | https://two.example |
    When the live blossom server list is dropped
    Then the mock relay subscription is closed

  # FR-001: 49293/transcript^20 (2026-11-30), 19589/transcript^549 (2026-08-19)
  @FR-001
  Scenario: Publishing a kind 10063 server list through fava surfaces in live reads
    Given a fava instance logged in as alice
    When alice publishes a server list containing
      | https://media.example |
    Then opening a live blossom server list for alice shows
      | https://media.example |
