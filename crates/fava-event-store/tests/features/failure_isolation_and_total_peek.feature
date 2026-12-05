Feature: Cache read errors and total stored event peek
  Backend IO failures surface as CacheError on cache queries, targeted metadata reads, and
  total-count peeks. Peeking total stored events reads the backend count and excludes ephemeral
  events.

  # FR-009: 2716/transcript^2444 (2026-10-13), updated 2026-12-03
  @FR-009
  Scenario: Backend read failures return CacheError on queries, metadata reads, and count peeks
    Given a cache whose physical backend fails all reads
    Then querying the cache for kind 0 fails with a cache error
    And latest for alice's kind 0 coordinate fails with a cache error
    And is_deleted for a probe event and alice fails with a cache error
    And peeking total stored events fails with a cache error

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
