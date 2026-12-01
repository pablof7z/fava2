Feature: Under-validating tags, arbitrary single-letter tags, and event extractors
  Events preserve arbitrary and malformed tags without over-validating. Root mapping functions
  extract well-formed typed values while skipping broken entries, and SingleLetterTag accepts and
  matches every ASCII letter in either case.

  # FR-005: 17541/transcript^10872 (2026-08-12), 6f0b5ae4 (2026-09-03), 49094/transcript^3808, ^4066, ^4128 (2026-11-04)
  @FR-005
  Scenario: Events preserve malformed tags while typed extractors skip broken entries
    Given an unsigned event of kind 3 by alice with raw tags
      | ["p", "{alice}"]            |
      | ["chocolate is nice!"]      |
      | ["p", "_@f7z.io"]           |
      | ["p", "relay1.com"]         |
      | ["p", "{bob}"]              |
      | ["e", "{event1}"]           |
      | ["e", "not-hex"]            |
      | ["a", "30023:{alice}:post"] |
      | ["a", "not-a-coord"]        |
      | ["t", "nostr"]              |
      | ["d", "slug"]               |
    Then the event preserves all 11 tags in order
    And extracting public_keys yields alice and bob
    And extracting event_ids yields event1
    And extracting coordinates yields "30023:{alice}:post"
    And extracting hashtags yields "nostr"
    And extracting identifier yields "slug"
    And extracting ids yields the event's own id
    And extracting authors yields alice

  # FR-005: 48301/transcript^107 (2026-10-25), 11308/transcript^38 (2026-07-28)
  @FR-005
  Scenario: Standard tag constructors build NIP-01 string arrays
    When standard tags are constructed for event1, alice, identifier "slug", hashtag "nostr", expiration 1700000000, and coordinate "30023:{alice}:slug" with relay "wss://relay.example"
    Then the constructed tags are
      | ["e", "{event1}"]                                  |
      | ["p", "{alice}"]                                   |
      | ["d", "slug"]                                      |
      | ["t", "nostr"]                                     |
      | ["expiration", "1700000000"]                       |
      | ["a", "30023:{alice}:slug", "wss://relay.example"] |

  # FR-006: 48301/transcript^721 (2026-10-26)
  @FR-006
  Scenario: Any ASCII single-letter tag lowercase or uppercase is accepted and indexed
    Given an unsigned event of kind 1 by alice with raw tags
      | ["x", "lower-val"] |
      | ["Y", "upper-y"]   |
      | ["Z", "upper-z"]   |
    Then filtering on single-letter tag "x" with value "lower-val" matches
    And filtering on single-letter tag "Y" with value "upper-y" matches
    And filtering on single-letter tag "Z" with value "upper-z" matches
    And filtering on single-letter tag "y" with value "upper-y" does not match
