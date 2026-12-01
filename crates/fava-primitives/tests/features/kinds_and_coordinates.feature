Feature: Plain numeric event kinds and coordinates
  Event kinds are plain u16 numbers with baseline KIND_* constants and classification helpers,
  never wrapped in a Kind newtype. Replaceable and addressable events derive NIP-01 coordinates.

  # FR-004: docs/specs/primitives.md L68-70 (2026-11-04), 49094/transcript^4066 (2026-11-04)
  @FR-004
  Scenario: Event kinds are plain numeric u16 values with constants and classification helpers
    Given the baseline kind constants
    Then the baseline kind constant values are
      | name                | value |
      | KIND_METADATA       | 0     |
      | KIND_TEXT_NOTE      | 1     |
      | KIND_CONTACT_LIST   | 3     |
      | KIND_EVENT_DELETION | 5     |
      | KIND_COMMENT        | 1111  |
      | KIND_RELAY_LIST     | 10002 |
    And kind classification reports
      | kind  | class       |
      | 0     | replaceable |
      | 1     | ordinary    |
      | 3     | replaceable |
      | 10002 | replaceable |
      | 20000 | ephemeral   |
      | 30023 | addressable |

  # FR-004, FR-008: 48301/transcript^107 (2026-10-25), 48739/transcript^214 (2026-10-27), docs/specs/primitives.md L68-70 (2026-11-04)
  @FR-004 @FR-008
  Scenario: Deriving and parsing coordinates for addressable, replaceable, and ordinary events
    Given an unsigned event of kind 30023 by alice with raw tags
      | ["d", "my-article"] |
    Then its coordinate is "30023:{alice}:my-article"
    And parsing "30023:{alice}:my-article" as a coordinate yields kind 30023, author alice, and identifier "my-article"
    Given an unsigned event of kind 0 by alice with no tags
    Then its coordinate is "0:{alice}:"
    Given an unsigned event of kind 1 by alice with no tags
    Then it has no coordinate
