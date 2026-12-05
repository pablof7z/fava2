Feature: Coordinate pointers, deletion markers, stop rollbacks, and event-only count
  MemoryStoreBackend stores caller-supplied coordinate pointers and deletion markers, retains
  metadata across hard deletes, rolls back unconfirmed writes on stop, and counts events only.

  # FR-006, FR-007: 01a152e2 L45 (2026-10-19), 6f7b4939 L70 (2026-10-23), 49079/transcript^342 (2026-11-02), 50905/transcript^493 (2026-11-25)
  @FR-006 @FR-007
  Scenario: Coordinate pointers, supplied deletion markers, hard removals, and event-only count
    Given a memory backend with capacity 16
    When the backend writes profile V1 by alice at time 1
    And the backend writes profile V2 by alice at time 2
    And the backend writes superseded profile V0 by alice at time 0
    Then latest for alice's kind 0 coordinate is V2 with no deletion cutoff
    And the backend count is 3
    When the backend writes deletion D by alice at time 4 deleting V2 and marking V2 deleted for alice and alice's kind 0 coordinate at cutoff 4
    Then reading by ID for V2 returns empty
    And latest for alice's kind 0 coordinate is V2 with deletion cutoff 4
    And is_deleted for V2 and alice is true
    And the backend count is 3

  # FR-006: 6f7b4939 L153 (2026-10-23), 50905/transcript^493 (2026-11-25), updated 2026-12-03
  @FR-006
  Scenario: Stopping retracts events, clears pointers only when current, and clears only matching markers
    Given a memory backend with capacity 16
    When the backend writes profile V1 by alice at time 1
    And the backend writes profile V2 by alice at time 2
    And the backend writes deletion D4 by alice at time 4 marking V1 deleted for alice and alice's kind 0 coordinate at cutoff 4
    And the backend writes deletion D5 by alice at time 5 marking V1 deleted for alice and alice's kind 0 coordinate at cutoff 5
    When the backend stops D4 unmarking V1 for alice and alice's kind 0 coordinate at cutoff 4
    Then latest for alice's kind 0 coordinate is V2 with deletion cutoff 5
    And is_deleted for V1 and alice is false
    When the backend stops D5 unmarking alice's kind 0 coordinate at cutoff 5
    Then latest for alice's kind 0 coordinate is V2 with no deletion cutoff
    When the backend stops V1
    Then latest for alice's kind 0 coordinate is V2 with no deletion cutoff
    When the backend stops V2
    Then reading by ID for V2 returns empty
    And latest for alice's kind 0 coordinate has no latest event and no deletion cutoff
