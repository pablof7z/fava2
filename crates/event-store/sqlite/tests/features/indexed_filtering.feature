Feature: Parsed indexed NIP-01 filter matching and limits
  fava-event-store-sqlite matches stored events by id, author, kind, inclusive time bounds, and
  single-letter tags, and honors per-filter limits with newest-first results.

  # FR-002: 794/transcript^8036 (2026-09-11), 48452/transcript^120 (2026-10-23)
  @FR-002
  Scenario: Matching stored events by id, author, kind, time bounds, single-letter tags, and filter unions
    Given an open file-backed SQLite store
    When signed note "n_alice_nostr" by alice at creation time 100 with content "a1" and tags is written
      | ["t", "nostr"] |
      | ["p", "{bob}"] |
    And signed note "n_alice_rust" by alice at creation time 200 with content "a2" and tags is written
      | ["t", "rust"]  |
      | ["T", "Upper"] |
    And signed profile "p_bob" by bob at creation time 300 with content "bob" and tags is written
      | ["t", "nostr"] |
    And the SQLite store is reopened
    Then reading by id "n_alice_rust" returns exactly "n_alice_rust"
    And reading by author alice kind 1 since 100 until 150 hashtag "nostr" returns exactly "n_alice_nostr"
    And reading by custom tag "T" value "Upper" returns exactly "n_alice_rust"
    And reading by custom tag "p" value "{bob}" returns exactly "n_alice_nostr"
    And reading by union of author bob and hashtag "rust" returns exactly "n_alice_rust,p_bob"

  # FR-002, FR-003: 10871/transcript^21 (2026-07-12), 48858/transcript^452 (2026-10-28), 48858/transcript^512 (2026-10-28)
  @FR-002 @FR-003
  Scenario: Honoring filter limits with newest-first matches
    Given an open file-backed SQLite store
    When signed note "n1" by alice at creation time 10 with content "1" and hashtag "nostr" is written
    And signed note "n2" by alice at creation time 20 with content "2" and hashtag "nostr" is written
    And signed note "n3" by alice at creation time 30 with content "3" and hashtag "nostr" is written
    And signed note "n4" by alice at creation time 40 with content "4" and hashtag "nostr" is written
    And signed note "n5" by alice at creation time 50 with content "5" and hashtag "nostr" is written
    And the SQLite store is reopened
    Then reading with limit 2 returns exactly "n5,n4"
    And reading by kind 1 with limit 3 returns exactly "n5,n4,n3"
    And reading by hashtag "nostr" with limit 2 returns exactly "n5,n4"
    And reading with limit 0 returns 0 events

  # FR-002: 794/transcript^8036 (2026-09-11)
  @FR-002
  Scenario: Empty filter alternative sets match nothing
    Given an open file-backed SQLite store
    When signed note "n1" by alice at creation time 100 with content "hello" and hashtag "nostr" is written
    Then reading with an empty ids filter returns 0 events
    And reading with an empty hashtag filter returns 0 events
