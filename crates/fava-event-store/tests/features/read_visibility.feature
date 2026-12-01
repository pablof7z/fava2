Feature: Accepted events are readable independently of physical writes
  fava-event-store indexes pending events, removals, coordinate state, deletion markers, and stop
  rollbacks in memory so reads reflect accepted changes before the physical backend finishes.

  # FR-001: 48277/transcript^370 (2026-10-17)
  @FR-001
  Scenario: Accepted events are readable before physical writing finishes
    Given physical writes are blocked
    When the cache accepts event A
    Then a matching cache query returns event A
    And the physical backend still lacks event A

  # FR-001, FR-005: 48277/transcript^370 (2026-10-17), 01a152e2 (2026-10-19), 50905/transcript^493 (2026-11-25)
  @FR-001 @FR-005
  Scenario: Unflushed coordinate updates and deletion markers are readable before physical writing finishes
    Given physical writes are blocked
    When the cache accepts profile V1 by alice at time 1
    And the cache accepts a deletion removing profile V1 and marking V1 deleted for alice
    Then querying the cache for kind 0 returns empty
    And querying the cache by ID for V1 returns empty
    And latest for alice's kind 0 coordinate names V1
    And is_deleted for V1 and alice is true
    And the physical backend still lacks V1 and the deletion marker for V1 and alice

  # FR-001, FR-008: 6f7b4939 /btw L153,162 & 48267/transcript^1231 (2026-10-23), 50905/transcript^493 (2026-11-25)
  @FR-001 @FR-008
  Scenario: Stopping an unconfirmed publication restores the coordinate pointer and clears deletion markers before physical writing finishes
    Given a gated cache with persisted profile V1 at time 1, profile V2 at time 2, and a deletion event D at time 5 marking V1 and alice's kind 0 coordinate at cutoff 5
    When the cache stops deletion D unmarking V1 and alice's kind 0 coordinate at cutoff 5 while writes are blocked
    And the cache stops profile V2 restoring V1 while writes are blocked
    Then latest for alice's kind 0 coordinate names V1 with no deletion cutoff
    And is_deleted for V1 and alice is false
    And versions for alice's kind 0 coordinate contain only V1
    And the physical backend still names V2 as latest for alice's kind 0 coordinate with deletion cutoff 5
    And the physical backend still marks V1 deleted for alice
