Feature: Cache query ordering, limits, version selection, deletion cutoffs, and expiry
  EventCache::query returns newest matches first, enforces per-filter limits with explicit limits
  winning over the default cap, selects current versions for broad queries and exact versions for
  ID queries, enforces coordinate deletion cutoffs, and excludes and deletes expired events without
  re-reading to refill vacated slots.

  # FR-004: 794/transcript^8036 (2026-09-11), 48858/transcript^452,488 (2026-10-28)
  @FR-004
  Scenario: Queries match NIP-01 filter dimensions and union multiple filters newest first
    Given a cache
    When the cache accepts note N1 by alice at time 10 tagged "t" = "nostr"
    And the cache accepts note N2 by bob at time 20 tagged "t" = "nostr"
    And the cache accepts note N3 by alice at time 30 tagged "t" = "rust"
    And the cache accepts profile P1 by bob at time 25
    Then querying the cache for author alice and tag "t" = "nostr" since 5 until 15 returns N1
    And querying the cache for tag "t" = "nostr" returns N2, N1
    And querying the cache with filters for author alice since 25 or kind 0 returns N3, P1

  # FR-004: 10871/transcript^21 (2026-07-12), 48858/transcript^452,488 (2026-10-28)
  @FR-004
  Scenario: Queries return newest matches first and honor explicit limits over the default cap
    Given a cache storing 505 notes by alice with creation times 1 through 505
    Then querying the cache with no explicit limit returns 500 events starting at time 505
    And querying the cache with explicit limit 3 returns 3 events starting at time 505
    And querying the cache with explicit limit 505 returns 505 events starting at time 505

  # FR-005: 48267 (2026-10-23), docs/specs/events.md L994-996
  @FR-005
  Scenario: Broad queries return only the current version while ID queries return exact stored versions
    Given a cache
    When the cache accepts profile V1 by alice at time 1
    And the cache accepts profile V2 by alice at time 2
    And the cache accepts superseded profile V0 by alice at time 0
    Then querying the cache for kind 0 returns only V2
    And querying the cache by ID for V1 returns only V1
    And querying the cache by ID for V0 returns only V0
    When the cache hard-deletes V2
    Then querying the cache for kind 0 returns empty
    And querying the cache by ID for V2 returns empty
    And querying the cache by ID for V1 returns only V1

  # FR-005: 48267 (2026-10-23), 50905/transcript^493 (2026-11-25)
  @FR-005
  Scenario: Broad queries hide versions at or before a coordinate deletion cutoff
    Given a cache
    When the cache accepts profile V1 by alice at time 1
    And the cache accepts profile V2 by alice at time 3
    And the cache accepts a coordinate deletion cutoff at time 4 removing V2 for alice's kind 0 coordinate
    And the cache accepts profile V3 by alice at time 5
    And the cache stops profile V3 without restoring a version
    Then querying the cache for kind 0 returns empty
    And querying the cache by ID for V1 returns only V1

  # FR-004, FR-006: 48858/transcript^512 (2026-10-28)
  @FR-004 @FR-006
  Scenario: Expired events are excluded from queries and deleted from storage without refilling the limit
    Given a cache whose backend directly holds expired note L at time 3 expiring at 2, live note M at time 2, and older live note O at time 1
    Then querying the cache with explicit limit 2 returns only M
    And the physical backend eventually deletes L
