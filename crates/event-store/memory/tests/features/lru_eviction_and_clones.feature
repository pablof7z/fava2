Feature: Configurable bounded LRU eviction and shared clone state
  fava-event-store-memory retains events, coordinate state, and deletion markers inside one
  configurable-capacity LRU shared across clones, evicting least-recently-used entries completely.

  # FR-001, FR-007: 18944/transcript^8, ^131 (2026-10-09), 48277/transcript^511 (2026-10-17), 49079/transcript^342 (2026-11-02)
  @FR-001 @FR-007
  Scenario: Bounded LRU evicts the oldest unused note when capacity is exceeded
    Given a memory backend with capacity 2
    When the backend writes note A by alice at time 1
    And the backend writes note B by alice at time 2
    And the backend writes note C by alice at time 3
    Then reading by ID for A returns empty
    And reading by ID for B returns only B
    And reading by ID for C returns only C
    And the backend count is 2

  # FR-001, FR-002: 18944/transcript^8, ^131 (2026-10-09)
  @FR-001 @FR-002
  Scenario: Reading a retained note refreshes its recency so the idle note evicts first
    Given a memory backend with capacity 2
    When the backend writes note A by alice at time 1
    And the backend writes note B by alice at time 2
    And the backend reads note A by ID
    And the backend writes note C by alice at time 3
    Then reading by ID for A returns only A
    And reading by ID for B returns empty
    And reading by ID for C returns only C

  # FR-001: 18944/transcript^131 (2026-10-09), 49112/transcript^1088 (2026-11-03)
  @FR-001
  Scenario: Deletion markers share the single LRU budget and are forgotten on eviction
    Given a memory backend with capacity 1
    When the backend writes deletion D by alice at time 2 marking note T by alice deleted
    Then is_deleted for T and alice is true
    And is_deleted for T and bob is false
    When the backend writes note N by alice at time 3
    Then is_deleted for T and alice is false
    And reading by ID for N returns only N

  # FR-002, FR-003, FR-007: 18944/transcript^8 (2026-10-09), 2716/transcript^8131 (2026-10-17)
  @FR-002 @FR-003 @FR-007
  Scenario: Cloned memory backend handles share retained events, recency, and evictions
    Given a memory backend with capacity 2 and a cloned handle
    When the backend writes note A by alice at time 1
    And the clone writes note B by alice at time 2
    And the backend reads note B by ID
    And the clone reads note A by ID
    Then the clone count is 2
    When the clone writes note C by alice at time 3
    Then reading by ID for B returns empty
    And reading by ID for A returns only A
    And reading by ID for C returns only C
