Feature: Building, reading, and editing kind 0 profiles
  fava-profile wraps EventBuilder (EventBuilderExt) for kind 0 metadata, reads and writes both
  JSON-stringified content and per-field tags, normalizes bare NIP-05 domains, tolerates
  broken events, and preserves unknown keys and unrelated tags on edit.

  # FR-001, FR-002, FR-003: 49962/transcript^18, ^173, ^280, ^352 (2026-11-04/05), 8274/transcript^19 (2026-05-25)
  @FR-001 @FR-002 @FR-003
  Scenario: Building a new kind 0 profile with NIP fields, NIP-05 normalization, and EventBuilderExt setters
    Given a new empty profile
    When the profile sets the named fields
      | name         | Pablo                           |
      | display_name | Pablo F                         |
      | about        | Building Nostr tools            |
      | picture      | https://example.com/me.png      |
      | banner       | https://example.com/banner.png  |
      | website      | https://f7z.io                  |
      | lud16        | pablo@f7z.io                    |
      | nip05        | f7z.io                          |
    And the profile creation time is set to 1000
    And the profile is finalized for alice
    Then the finalized event has kind 0
    And the finalized event has creation time 1000
    And the finalized event's JSON content equals
      """
      {
        "name": "Pablo",
        "display_name": "Pablo F",
        "about": "Building Nostr tools",
        "picture": "https://example.com/me.png",
        "banner": "https://example.com/banner.png",
        "website": "https://f7z.io",
        "lud16": "pablo@f7z.io",
        "nip05": "_@f7z.io"
      }
      """
    And the finalized event's tags contain
      | ["name", "Pablo"]                           |
      | ["display_name", "Pablo F"]                 |
      | ["about", "Building Nostr tools"]           |
      | ["picture", "https://example.com/me.png"]   |
      | ["banner", "https://example.com/banner.png"]|
      | ["website", "https://f7z.io"]               |
      | ["lud16", "pablo@f7z.io"]                   |
      | ["nip05", "_@f7z.io"]                       |

  # FR-002, FR-003: 49962/transcript^146, ^173, ^352 (2026-11-05)
  @FR-002 @FR-003
  Scenario: Reading and writing arbitrary keys and a full NIP-05 address
    Given a new empty profile
    When the profile sets nip05 to "pablo@f7z.io"
    And the profile sets generic field "pronouns" to JSON '"they/them"'
    And the profile sets generic field "bot" to JSON 'true'
    And the profile is finalized for alice
    Then reading nip05 from the profile returns "pablo@f7z.io"
    And reading generic field "pronouns" from the profile returns JSON '"they/them"'
    And the finalized event's JSON content equals
      """
      {
        "nip05": "pablo@f7z.io",
        "pronouns": "they/them",
        "bot": true
      }
      """
    And the finalized event's tags contain
      | ["nip05", "pablo@f7z.io"]   |
      | ["pronouns", "they/them"]   |
      | ["bot", "true"]             |

  # FR-003: 49962/transcript^352 (2026-11-05)
  @FR-003
  Scenario: Reading a kind 0 profile encoded only in JSON content
    Given an existing kind 0 event by alice with raw content '{"name":"Alice","about":"Builder"}' and no tags
    When a profile is read from that event
    Then reading name from the profile returns "Alice"
    And reading about from the profile returns "Builder"

  # FR-003: 49962/transcript^352 (2026-11-05)
  @FR-003
  Scenario: Reading a kind 0 profile encoded only in tags
    Given an existing kind 0 event by bob with empty content and tags
      | ["name", "Bob"]                            |
      | ["picture", "https://example.com/bob.png"] |
    When a profile is read from that event
    Then reading name from the profile returns "Bob"
    And reading picture from the profile returns "https://example.com/bob.png"

  # FR-004: 49962/transcript^18 (2026-11-04), 1911/transcript^2696, ^4686 (2026-08-24/25), Claude db811207 L889 (2026-10-28)
  @FR-004
  Scenario: Editing an existing profile preserves unknown JSON keys and unrelated tags
    Given an existing kind 0 event by alice at creation time 1000 with raw content '{"name":"Alice","custom":{"tier":2},"lud06":"lnurl1old"}' and tags
      | ["t", "nostr"] |
    When a profile is read from that event
    And the profile sets about to "my new bio"
    And the profile is finalized for alice
    Then the finalized event has kind 0
    And the finalized event has a different id and creation time from the existing event
    And the finalized event's JSON content equals
      """
      {
        "name": "Alice",
        "about": "my new bio",
        "custom": {"tier": 2},
        "lud06": "lnurl1old"
      }
      """
    And the finalized event's tags contain
      | ["t", "nostr"]         |
      | ["about", "my new bio"]|

  # FR-004: 1284/transcript^2101 (2026-09-03)
  @FR-004
  Scenario: Tolerant decoding handles malformed JSON content and recovers on edit
    Given an existing kind 0 event by alice with raw content 'not valid json' and tags
      | ["t", "keep"] |
    When a profile is read from that event
    Then reading name from the profile returns nothing
    And reading generic field "name" from the profile returns nothing
    When the profile sets name to "Recovered"
    And the profile is finalized for alice
    Then the finalized event's JSON content equals
      """
      {
        "name": "Recovered"
      }
      """
    And the finalized event's tags contain
      | ["t", "keep"]         |
      | ["name", "Recovered"] |

  # FR-004: 1284/transcript^2101 (2026-09-03), 49962/transcript^146 (2026-11-05)
  @FR-004
  Scenario: Wrong-typed JSON field reads as absent from typed reader and as-is from generic get
    Given an existing kind 0 event by alice with raw content '{"name":42,"about":"hello"}' and no tags
    When a profile is read from that event
    Then reading name from the profile returns nothing
    And reading generic field "name" from the profile returns JSON '42'
    And reading about from the profile returns "hello"
