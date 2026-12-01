Feature: JSON drafts and output serialization
  EventBuilder::try_from accepts a JSON object directly without parsing JSON text, allows a missing
  kind until finalization while keeping the draft editable, keeps preset event fields from JSON, and
  serializes all seven event fields with nulls for unset ones.

  # FR-003: Codex 01a1780b L128 (2026-10-26)
  @FR-003
  Scenario: A JSON draft without a kind fails finalize, stays editable, and succeeds once kind is set
    Given a draft loaded from the JSON value:
      """
      {
        "content": "hello world",
        "created_at": 10000,
        "tags": [["hello"]]
      }
      """
    When the draft is finalized for alice
    Then finalizing fails with missing kind
    When the draft's kind is set to 1
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 1, author alice, and content "hello world"
    And the finalized event has the creation time 10000
    And the finalized event has its computed id and no signature
    And the finalized event's tags are
      | ["hello"] |

  # FR-003, FR-004: db811207 L889 (2026-10-28)
  @FR-003 @FR-004
  Scenario: A JSON draft with a preset wrong id keeps that id and fails event verification
    Given a draft loaded from the JSON value:
      """
      {
        "id": "0000000000000000000000000000000000000000000000000000000000000000",
        "kind": 1
      }
      """
    When the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has the all-zero id
    And verifying the finalized event fails with id mismatch

  # FR-003: Codex 01a1780b L380 (2026-10-26)
  @FR-003
  Scenario: Non-object JSON values are rejected instead of parsed as JSON text
    When loading a draft from the JSON value:
      """
      "{\"kind\": 1}"
      """
    Then loading from JSON fails
    When loading a draft from the JSON value:
      """
      [1, "hello"]
      """
    Then loading from JSON fails

  # FR-003: Codex 01a17d1b L12 (2026-10-27), db811207 (2026-10-28)
  @FR-003
  Scenario: Serializing a draft outputs all seven event fields and reloads to the same event
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's content is set to "hello world"
    And the draft's creation time is set to 10000
    And the draft appends the raw tags
      | ["t", "nostr"] |
    Then serializing the draft produces the JSON:
      """
      {
        "id": null,
        "pubkey": null,
        "created_at": 10000,
        "kind": 1,
        "tags": [["t", "nostr"]],
        "content": "hello world",
        "sig": null
      }
      """
    And reloading the serialized draft and finalizing for alice matches finalizing the draft for alice
