Feature: Cache read failure isolation and total stored event peek
  Backend IO failures never surface errors on cache queries (returning empty instead) and return
  None for targeted metadata or total-count peeks. Peeking total stored events reads the backend
  count and excludes ephemeral events.

  # FR-009: 2716/transcript^2444 (2026-10-13)
  @FR-009
  Scenario: Backend read failures return empty query results and absent metadata without surfacing errors
    Given a cache whose physical backend fails all reads
    Then querying the cache for kind 0 returns empty
    And latest for alice's kind 0 coordinate is unavailable
    And versions for alice's kind 0 coordinate are unavailable
    And is_deleted for a probe event and alice is unavailable
    And peeking total stored events is unavailable

  # FR-002, FR-010: 48528/transcript^63 (2026-10-19), 49079/transcript^342 (2026-11-02)
  @FR-002 @FR-010
  Scenario: Peeking total stored events reads the backend count and excludes ephemeral writes
    Given physical writes are blocked
    Then peeking total stored events returns 0
    When the cache accepts ephemeral kind 20001 event E at time 1
    And the cache accepts event A
    Then peeking total stored events returns 0
    When all queued physical writes finish
    Then peeking total stored events returns 1
