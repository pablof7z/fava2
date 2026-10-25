Feature: Accepted events are readable independently of physical writes

  Scenario: Accepted events are readable before physical writing finishes
    Given physical writes are blocked
    When the cache accepts event A
    Then a matching cache query returns event A
    And the physical backend still lacks event A
