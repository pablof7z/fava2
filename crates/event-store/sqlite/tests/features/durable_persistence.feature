Feature: Durable file-backed persistence across reopen
  fava-event-store-sqlite persists parsed event fields, full ordered tags, and confirmed relay
  associations on disk across reopen, and removes hard-deleted events from reads and total count.

  # FR-001, FR-006: 6937/transcript^45 (2026-08-17), 48262/transcript^5009 (2026-10-22), 49079/transcript^342 (2026-11-02)
  @FR-001 @FR-006
  Scenario: Persisting parsed event fields, full ordered tags, and confirmed relays across reopen
    Given an open file-backed SQLite store
    When signed note "n1" by alice at creation time 1000 with content "hello sqlite" and relays "wss://one.example,wss://two.example" and tags is written
      | ["t", "nostr"]           |
      | ["odd", "", "third"]     |
      | ["t", "nostr"]           |
      | ["alone"]                |
    And the SQLite store is reopened
    Then reading by id "n1" returns 1 event
    And the returned event "n1" has content "hello sqlite"
    And the returned event "n1" is signed
    And the returned event "n1" has creation time 1000
    And the returned event "n1" has exact ordered tags
      | ["t", "nostr"]           |
      | ["odd", "", "third"]     |
      | ["t", "nostr"]           |
      | ["alone"]                |
    And the returned event "n1" has confirmed relays "wss://one.example,wss://two.example"
    And the stored event count is 1

  # FR-001, FR-006: 9060/transcript^95 (2026-08-18), 49079/transcript^342 (2026-11-02)
  @FR-001 @FR-006
  Scenario: Hard-deleting an event removes it from reads and total count across reopen
    Given an open file-backed SQLite store
    When signed note "n1" by alice at creation time 1000 with content "first" is written
    And signed note "n2" by alice at creation time 1001 with content "second" is written
    And the SQLite store is reopened
    Then the stored event count is 2
    When a change hard-deletes "n1"
    And the SQLite store is reopened
    Then reading by id "n1" returns 0 events
    And reading by id "n2" returns 1 event
    And the stored event count is 1
