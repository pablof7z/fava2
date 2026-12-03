Feature: Public lists of any kind
  fava-nip51 edits public list items in an event's tags for any caller-chosen kind, inherits
  EventBuilder setters through EventBuilderExt, and leaves untouched content byte for byte.

  # FR-001, FR-002, FR-003: 48997/transcript^572 (2026-11-02), 17748/transcript^2017 (2026-08-14)
  @FR-001 @FR-002 @FR-003
  Scenario: Building a public list of an arbitrary kind from scratch
    Given an empty list
    When the list kind is set to 12345
    And the list adds the public items
      | ["p", "{alice}"] |
      | ["t", "nostr"]   |
    And the list creation time is set to 1000
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 12345
    And the finalized event has creation time 1000
    And the finalized event has empty content
    And the finalized event's public tags are
      | ["p", "{alice}"] |
      | ["t", "nostr"]   |

  # FR-003, FR-008: 17599/transcript^288 (2026-08-12), 1153/transcript^5617 (2026-09-04), db811207 (2026-10-28)
  @FR-003 @FR-008
  Scenario: Editing public items on an existing event produces a new event
    Given an existing event of kind 12345 by alice at creation time 1000 with public tags
      | ["d", "reading"] |
      | ["p", "{alice}"] |
      | ["p", "{bob}"]   |
    When a list starts from that event
    And the list removes the public item '["p", "{alice}"]'
    And the list adds the public items
      | ["p", "{carol}"] |
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 12345
    And the finalized event has a different id and creation time from the existing event
    And the finalized event's public tags are
      | ["d", "reading"] |
      | ["p", "{bob}"]   |
      | ["p", "{carol}"] |

  # FR-005: 17539/transcript^22858 (2026-08-13), 9417d933 line 608 (2026-11-05)
  @FR-005
  Scenario: Public edits on an undecrypted event preserve its encrypted content untouched
    Given an existing event of kind 10000 by alice with content "ciphertext-nip04?iv=abc" and public tags
      | ["p", "{alice}"] |
    When a list starts from that event
    And the list adds the public items
      | ["p", "{bob}"] |
    And the list removes the public item '["p", "{alice}"]'
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event has content "ciphertext-nip04?iv=abc"
    And the finalized event's public tags are
      | ["p", "{bob}"] |
