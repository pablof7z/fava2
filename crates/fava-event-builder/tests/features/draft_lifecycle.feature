Feature: Draft lifecycle, field overrides, and deriving from an event
  EventBuilder starts empty with no pinned author, accepts plain numeric kinds, reads and filters
  tags/content through EventBuilderExt (which wrappers inherit), keeps any preset event fields on finalize,
  never signs, and derives a new draft from an existing event with id, pubkey, created_at and sig
  cleared.

  # FR-001, FR-002: 1634/transcript^287 (2026-08-29), 48301/transcript^201 (2026-10-25), Codex 01a1780b L128 (2026-10-26)
  @FR-001 @FR-002
  Scenario: Building and finalizing a draft fills author, current time, and id without signing
    Given an empty draft
    When the draft's kind is set to 1000
    And the draft's content is set to "hello world"
    And the draft appends the raw tags
      | ["t", "nostr"] |
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 1000, author alice, and content "hello world"
    And the finalized event has a current creation time
    And the finalized event has its computed id and no signature
    And the finalized event's tags are
      | ["t", "nostr"] |

  # FR-001: 48301/transcript^201 (2026-10-25), Codex 01a1780b L128 (2026-10-26)
  @FR-001
  Scenario: Finalizing preserves an explicit creation time
    Given an empty draft
    When the draft's kind is set to 1000
    And the draft's creation time is set to 10000
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has the creation time 10000
    And the finalized event has its computed id and no signature

  # FR-007: 7d04c8c2 L681, L751 (2026-11-02)
  @FR-007
  Scenario: Reading content and tags and removing tags on a draft
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's content is set to "hello"
    And the draft appends the raw tags
      | ["t", "a"] |
      | ["t", "b"] |
      | ["d", "c"] |
    And the draft removes tags whose first value is "a"
    Then reading the draft's content returns "hello"
    And reading the draft's tags returns
      | ["t", "b"] |
      | ["d", "c"] |

  # FR-007: 7d04c8c2 L608, L681 (2026-11-02), 9417d933 L294, L516 (2026-11-05)
  @FR-007
  Scenario: A wrapper implementing EventBuilderExt inherits setters and converts into Publishable
    Given a custom EventBuilderExt wrapper
    When the wrapper sets kind 1, content "from wrapper", and tag '["t", "nostr"]'
    And the wrapper converts into Publishable and finalizes for alice
    Then finalizing succeeds
    And the finalized event has kind 1, author alice, and content "from wrapper"
    And the finalized event's tags are
      | ["t", "nostr"] |

  # FR-004: db811207 L889 (2026-10-28)
  @FR-004
  Scenario: A preset wrong id is kept by finalize and fails event verification
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's id is set to all zeros
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has the all-zero id
    And verifying the finalized event fails with id mismatch

  # FR-004: db811207 L889 (2026-10-28)
  @FR-004
  Scenario: A preset signature is kept by finalize while the id is still computed
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's signature is set to a preset signature
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has its computed id and the preset signature
    And verifying the finalized event fails with invalid signature

  # FR-004: db811207 L889 (2026-10-28)
  @FR-004
  Scenario: A preset pubkey is kept instead of the finalize author
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's pubkey is set to bob
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 1, author bob, and content ""
    And the finalized event has its computed id and no signature

  # FR-005: db811207 L889 (2026-10-28)
  @FR-005
  Scenario: Starting a draft from an existing event keeps kind, tags, and content and clears metadata
    Given the signed event original of kind 30023 by bob at creation time 10000 with content "article" and the tags
      | ["d", "intro"] |
    When a draft starts from the event original
    And the draft appends the raw tags
      | ["t", "new-tag"] |
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 30023, author alice, and content "article"
    And the finalized event has a different id and creation time from the event original
    And the finalized event has its computed id and no signature
    And the finalized event's tags are
      | ["d", "intro"]   |
      | ["t", "new-tag"] |
