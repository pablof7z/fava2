Feature: Producer closure and drop-driven resource teardown
  Dropping the last producer or calling close() ends future wakes while preserving the final
  snapshot and releasing source-attached resources; derived views retain upstream keep_alive
  resources until dropped and close once every input has closed.

  # FR-006: 1165/transcript^213 (2026-09-06), 48804/transcript^164 (2026-10-28)
  @FR-006
  Scenario: Dropping the last producer closes attached views while preserving the final snapshot
    Given a live text value "account" initialized with "alice"
    And a live view "reader" attached to "account"
    When the live text value "account" is updated to "bob"
    And the live text value "account" producer is dropped
    Then the view "reader" reports closed
    And awaiting a change on view "reader" wakes once
    And the view "reader" snapshot reads "bob"
    And awaiting a change on view "reader" reports closed

  # FR-006: 1165/transcript^213 (2026-09-06), 48804/transcript^136 (2026-10-28)
  @FR-006
  Scenario: Derived views retain upstream keep_alive resources until the last derived view drops
    Given a live number "source" initialized with 0
    And a derived input view "upstream" mapped from "source" retaining resource "sub_work" via keep_alive
    And a downstream view "downstream" mapped from number view "upstream"
    When the number view "upstream" is dropped
    Then the tracked resource "sub_work" is still alive
    When the number view "downstream" is dropped
    Then the tracked resource "sub_work" is released

  # FR-006: 48804/transcript^164 (2026-10-28)
  @FR-006
  Scenario: Closing a source producer releases its keep_alive resource even while views stay held
    Given a live text value "status" initialized with "open"
    And a source view "first" attached to "status" retaining resource "relay_req" via keep_alive
    And a live view "second" is cloned from view "first"
    When the live text value "status" is updated to "final"
    And the live text value "status" producer is closed
    Then the tracked resource "relay_req" is released
    And the view "first" reports closed
    And the view "first" snapshot reads "final"
    And the view "second" snapshot reads "final"

  # FR-006: 1165/transcript^213 (2026-09-06)
  @FR-006
  Scenario: A derived view closes only once all of its inputs have closed
    Given a live number "left" initialized with 1
    And a live number "right" initialized with 2
    And a zipped sum view "combined" from "left" and "right"
    When the live number "left" producer is closed
    Then the number view "combined" reports open
    When the live number "right" is updated to 3
    Then awaiting a change on number view "combined" wakes once
    And the number view "combined" snapshot reads 4
    When the live number "right" producer is closed
    Then the number view "combined" reports closed
    And awaiting a change on number view "combined" reports closed
