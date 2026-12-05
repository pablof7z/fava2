Feature: Persisted deletion markers, coordinate latest-version tracking, and stop rollback
  fava-event-store-sqlite persists author-qualified ID deletion markers, monotonic coordinate
  deletion cutoffs, coordinate latest-version pointers, and unconfirmed-publication rollbacks across
  reopen.

  # FR-005: 9060/transcript^95 (2026-08-18), 01a152e2 (2026-10-19), 50905/transcript^493 (2026-11-25)
  @FR-005
  Scenario: Deletion markers and monotonic coordinate cutoffs persist across reopen after event removal
    Given an open file-backed SQLite store
    When signed profile "v1" by alice at creation time 100 with content "profile-v1" is written
    And a deletion change removes "v1", marks "v1" deleted for alice, and sets profile deletion cutoff 200 for alice
    And a marker-only change sets profile deletion cutoff 150 for alice
    And a marker-only change sets profile deletion cutoff 300 for alice
    And the SQLite store is reopened
    Then reading by id "v1" returns 0 events
    And "v1" is marked deleted for alice
    And "v1" is not marked deleted for bob
    And the latest state for alice profile has latest event "v1" and deletion cutoff 300

  # FR-005: 48267 (2026-10-23), 50905/transcript^493 (2026-11-25)
  @FR-005
  Scenario: Coordinate latest-version pointer tracks current version and ignores superseded writes
    Given an open file-backed SQLite store
    When signed article "v1" by alice with identifier "hello" at creation time 100 is written
    And signed article "v2" by alice with identifier "hello" at creation time 200 is written
    And superseded signed article "v0" by alice with identifier "hello" at creation time 50 is written
    And the SQLite store is reopened
    Then the latest state for alice article "hello" has latest event "v2" and no deletion cutoff
    And reading by id "v0" returns 1 event
    And reading by id "v1" returns 1 event
    And reading by id "v2" returns 1 event

  # FR-005: 50905/transcript^493 (2026-11-25), updated 2026-12-03
  @FR-005
  Scenario: Stopping an unconfirmed event clears its coordinate pointer and matching deletion markers across reopen
    Given an open file-backed SQLite store
    When signed profile "v1" by alice at creation time 100 with content "v1" is written
    And signed profile "v2" by alice at creation time 200 with content "v2" is written
    And signed deletion event "d1" by alice at creation time 250 marks "v1" deleted and sets profile deletion cutoff 250
    And stopping "d1" attempts to unmark profile deletion cutoff 150 for alice
    Then "v1" is marked deleted for alice
    And the latest state for alice profile has latest event "v2" and deletion cutoff 250
    When stopping "d1" unmarks "v1" for alice and profile deletion cutoff 250 for alice
    And stopping "v2"
    And the SQLite store is reopened
    Then reading by id "d1" returns 0 events
    And reading by id "v2" returns 0 events
    And reading by id "v1" returns 1 event
    And "v1" is not marked deleted for alice
    And the latest state for alice profile has no latest event and no deletion cutoff
