Feature: Per-publication JSON persistence and restart reload
  fava-publications-store-json persists each unfinished publication as one plain JSON file
  named <publication-id>.json in an app-provided directory, reloads full records across restart,
  and loads missing or empty directories cleanly.

  # FR-004: 5/transcript^3760 (2026-10-07)
  @FR-004
  Scenario: Loading from a missing or empty directory returns no publications
    Given a JSON publication store pointed at a directory that does not exist
    When publications are loaded from the store
    Then loading succeeds with 0 publications
    And the store directory still does not exist
    Given an empty store directory containing a non-JSON file "notes.txt"
    When publications are loaded from the store
    Then loading succeeds with 0 publications

  # FR-001, FR-002: 5/transcript^3760 (2026-10-07), 2716/transcript^1221 (2026-10-10)
  @FR-001 @FR-002
  Scenario: Saving an unfinished publication creates its JSON file and reloads across restart
    Given a JSON publication store in a fresh directory
    When an unfinished publication "offline-note" authored by alice with session alice targeting "wss://relay1.example" is saved
    Then a JSON file exists for publication "offline-note" in the store directory
    When a fresh JSON publication store opens the same directory and loads publications
    Then loading succeeds with 1 publication
    And the loaded publication "offline-note" is unsigned, authored by alice, has session alice, routing unfinished, not stopped, and targets
      | wss://relay1.example |

  # FR-001, FR-002, FR-005: 5/transcript^3760 (2026-10-07), 2716/transcript^1221 (2026-10-10), 946/transcript^5995 (2026-09-06)
  @FR-001 @FR-002 @FR-005
  Scenario: Saving progress updates replaces the file and preserves signed state, session, targets, and answers across restart
    Given a JSON publication store in a fresh directory
    When an unfinished publication "progress-note" authored by bob with session alice targeting "wss://r1.example" is saved
    And publication "progress-note" is updated with a signature, additional target "wss://r2.example", routing finished, and an accepted answer "stored" from "wss://r1.example"
    And publication "progress-note" is saved again
    Then the store directory contains 1 JSON file
    When a fresh JSON publication store opens the same directory and loads publications
    Then loading succeeds with 1 publication
    And the loaded publication "progress-note" is signed, authored by bob, has session alice, routing finished, not stopped, and targets
      | wss://r1.example |
      | wss://r2.example |
    And the loaded publication "progress-note" has relay answers
      | wss://r1.example | accepted | stored |
