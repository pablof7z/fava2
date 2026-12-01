Feature: Additive relay merging and signature upgrades across writes
  fava-event-store-sqlite unions confirmed relay associations in a separate table and fills a
  missing signature on repeated same-ID writes without altering created_at.

  # FR-004: 01a152e2 (2026-10-19), 48262/transcript^5009 (2026-10-22), 48267/transcript^1500 (2026-10-23)
  @FR-004
  Scenario: Repeated writes for the same event ID union confirmed relays without altering created_at
    Given an open file-backed SQLite store
    When signed note "n1" by alice at creation time 1000 with content "gm" and relays "wss://one.example" is written
    And the same event "n1" is written again with relays "wss://two.example"
    And the same event "n1" is written again with relays "wss://one.example"
    And the SQLite store is reopened
    Then reading by id "n1" returns 1 event
    And the returned event "n1" has creation time 1000
    And the returned event "n1" has confirmed relays "wss://one.example,wss://two.example"
    And the stored event count is 1

  # FR-004: 01a152e2 (2026-10-19), 48262/transcript^5009 (2026-10-22)
  @FR-004
  Scenario: Unsigned event upgrades to signed without losing earlier or later relays
    Given an open file-backed SQLite store
    When unsigned note "n1" by alice at creation time 1000 with content "draft" and relays "wss://one.example" is written
    And the signed version of "n1" is written with relays "wss://two.example"
    And the unsigned version of "n1" is written again with relays "wss://three.example"
    And the SQLite store is reopened
    Then reading by id "n1" returns 1 event
    And the returned event "n1" is signed
    And the returned event "n1" has confirmed relays "wss://one.example,wss://two.example,wss://three.example"
