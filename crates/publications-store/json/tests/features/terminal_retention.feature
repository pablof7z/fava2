Feature: Terminal publication file removal
  When a publication becomes terminal — either explicitly stopped or signed with routing finished
  and every target answered — fava-publications-store-json removes its <publication-id>.json file
  so completed or stopped publications are not reloaded across restarts.

  # FR-003: 5/transcript^3760 (2026-10-07), 48262/transcript^6251 (2026-10-23)
  @FR-003
  Scenario: Saving a stopped publication removes its JSON file and keeps other unfinished publications
    Given a JSON publication store in a fresh directory
    When an unfinished publication "keep-me" authored by alice with session alice targeting "wss://r1.example" is saved
    And an unfinished publication "stop-me" authored by alice with session alice targeting "wss://r1.example" is saved
    Then the store directory contains 2 JSON files
    When publication "stop-me" is marked stopped and saved
    Then no JSON file exists for publication "stop-me" in the store directory
    And a JSON file exists for publication "keep-me" in the store directory
    When a fresh JSON publication store opens the same directory and loads publications
    Then loading succeeds with 1 publication
    And the loaded publication "keep-me" is unsigned, authored by alice, has session alice, routing unfinished, not stopped, and targets
      | wss://r1.example |

  # FR-003: 17772/transcript^329 (2026-08-15), 9060/transcript^88 (2026-08-18), 48262/transcript^6251 (2026-10-23)
  @FR-003
  Scenario: Saving a completed publication removes its JSON file once signed, routing finished, and every target answered
    Given a JSON publication store in a fresh directory
    When an unfinished publication "finish-me" authored by alice with session alice targeting "wss://r1.example" is saved
    And publication "finish-me" is updated with a signature, additional target "wss://r2.example", routing finished, and an accepted answer "ok" from "wss://r1.example"
    And publication "finish-me" is saved again
    Then a JSON file exists for publication "finish-me" in the store directory
    When publication "finish-me" receives a refused answer "blocked" from "wss://r2.example" and is saved
    Then no JSON file exists for publication "finish-me" in the store directory
    When a fresh JSON publication store opens the same directory and loads publications
    Then loading succeeds with 0 publications

  # FR-003: 5/transcript^3760 (2026-10-07), 48262/transcript^6251 (2026-10-23)
  @FR-003
  Scenario: Saving a terminal publication whose file is already absent succeeds cleanly
    Given a JSON publication store in a fresh directory
    When a stopped publication "never-saved" authored by alice with session alice targeting "wss://r1.example" is saved
    Then the last save succeeded
    And the store directory still does not exist
    When publications are loaded from the store
    Then loading succeeds with 0 publications
