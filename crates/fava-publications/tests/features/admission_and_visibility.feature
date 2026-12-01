Feature: Single publishing door and immediate optimistic visibility
  fava-publications admits EventBuilders and already-signed Events through one publishing door,
  persists durable records through the supplied PublicationStore, emits events immediately with
  empty confirmed relays, projects intended targets separately, and fails fast on missing delivery
  paths or invalid signers.

  # FR-001, FR-002, FR-004: 19589/transcript^558, 49962/transcript^262, 1190/transcript^1492, 50744/transcript^287
  @FR-001 @FR-002 @FR-004
  Scenario: Publishing an EventBuilder persists it and makes it immediately visible locally
    Given an open publications instance
    When alice publishes a kind 1 builder with content "hello offline" to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    And the stored record for the publication is authored by alice with session alice
    And the stored record for the publication is unsigned
    And on_event emitted the publication event with confirmed relays
    And on_intended_relays projected the publication event with relays
      | wss://r1.example |

  # FR-001, FR-002: 11308/transcript^39, 48802/transcript^260
  @FR-001 @FR-002
  Scenario: Republishing another author's signed event preserves its author and signature
    Given an open publications instance with delivery started
    And an already-signed event by bob with content "cool post"
    When alice republishes that signed event to exclusive relays
      | wss://archive.example |
    Then publishing succeeds
    And the stored record for the publication is authored by bob with session alice
    And the stored record for the publication keeps the original event id and signature
    And the publication eventually reaches relay "wss://archive.example" as accepted
    And relay "wss://archive.example" received the exact signed event

  # FR-001: docs/specs/publications.md L738 (2026-09-10)
  @FR-001
  Scenario: Publishing the same event twice creates two independent publications
    Given an open publications instance
    And an already-signed event by alice with content "idempotent"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    And alice republishes that signed event a second time to exclusive relays
      | wss://r1.example |
    Then the two publications have distinct publication ids
    And the store contains 2 publication records

  # FR-003: docs/specs/publications.md L687, L890
  @FR-003
  Scenario: Missing delivery path or invalid signer fails fast without saving or emitting
    Given an open publications instance
    And an already-signed event by alice with content "no path"
    When alice publishes that signed event with relays disabled
    Then publishing fails with no delivery path
    When alice publishes an unsigned event authored by alice with no signer to exclusive relay "wss://r1.example"
    Then publishing fails with no signer
    When bob publishes an unsigned event authored by alice with bob's signer to exclusive relay "wss://r1.example"
    Then publishing fails with signer mismatch
    And the store contains 0 publication records
    And on_event emitted 0 events

  # FR-004: 5/transcript^3760, 2716/transcript^3157
  @FR-004
  Scenario: Initial store failure aborts admission while later store failures do not stop progress
    Given an open publications instance backed by a store that always fails saves
    And an already-signed event by alice with content "cannot admit"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    Then publishing fails with a store error
    And on_event emitted 0 events
    Given an open publications instance backed by a store that fails after admission
    And an already-signed event by alice with content "survives later failure"
    When alice republishes that signed event to exclusive relays
      | wss://r1.example |
    Then publishing succeeds
    When relay "wss://r1.example" answers accepted with "stored"
    Then the publication's live state shows relay "wss://r1.example" as "accepted: stored"
    And the publication is terminal
