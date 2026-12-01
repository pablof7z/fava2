Feature: Derived live values and reactive composition
  Derived views built with map, zip, all, and derived compute lazily on read, reuse cached
  results until inputs move, never mix old and new snapshots from a shared upstream source,
  and deduplicate shared diamond paths.

  # FR-004, FR-005: 17541/transcript^10872 (2026-08-12), 794/transcript^3593-3611 (2026-09-10)
  @FR-004 @FR-005
  Scenario: Derived views compute lazily on read and memoize until an input changes
    Given a live number "count" initialized with 1
    And a counted doubled view "doubled" mapped from "count"
    When the live number "count" is updated to 2
    And the live number "count" is updated to 3
    And the live number "count" is updated to 4
    Then the computation count for "doubled" is 0
    When the number view "doubled" snapshot is read twice
    Then the last number snapshot reads 8
    And the computation count for "doubled" is 1
    When the live number "count" is updated to 5
    Then awaiting a change on number view "doubled" wakes once
    And the number view "doubled" snapshot reads 10
    And the computation count for "doubled" is 2

  # FR-004, FR-005: 019ffa33 (2026-08-13), 794/transcript^3593-3611 (2026-09-10)
  @FR-004 @FR-005
  Scenario: Derived views sharing one upstream source never mix old and new values
    Given a live text value "account" initialized with "alice"
    And a follows-minus-mutes view "visible" derived from "account" via zip and map
    Then the set view "visible" snapshot contains only
      | alice-friend |
    When the live text value "account" is updated to "bob"
    Then awaiting a change on set view "visible" wakes once
    And the set view "visible" snapshot contains only
      | bob-friend |

  # FR-004: 17599/transcript^288 (2026-08-12), 49094/transcript^10 (2026-11-03)
  @FR-004
  Scenario: Combining a dynamic list of live views with all()
    Given a live number "alice" initialized with 1
    And a live number "carol" initialized with 10
    And a collected all() view "collected" watching live numbers
      | alice |
    Then the collected view "collected" snapshot reads
      | 1 |
    When the list behind "collected" changes to live numbers
      | alice |
      | carol |
    Then awaiting a change on collected view "collected" wakes once
    And the collected view "collected" snapshot reads
      | 1  |
      | 10 |
    When the live number "carol" is updated to 11
    Then awaiting a change on collected view "collected" wakes once
    And the collected view "collected" snapshot reads
      | 1  |
      | 11 |

  # FR-004, FR-005: 794/transcript^3611 (2026-09-10), 50739/transcript^4401 (2026-11-09)
  @FR-004 @FR-005
  Scenario: Custom multi-input derivations and deep shared diamonds stay consistent
    Given a live number "left" initialized with 2
    And a live number "right" initialized with 3
    And a derived sum view "sum" built with Live::derived from "left" and "right"
    And a live number "seed" initialized with 1
    And a 20-layer shared diamond view "diamond" derived from "seed"
    Then the number view "sum" snapshot reads 5
    And the number view "diamond" snapshot reads 1048576
    When the live number "left" is updated to 10
    And the live number "seed" is updated to 2
    Then awaiting a change on number view "sum" wakes once
    And the number view "sum" snapshot reads 13
    And awaiting a change on number view "diamond" wakes once
    And the number view "diamond" snapshot reads 2097152
