Feature: Boundary-driven multi-relay pagination
  fava-feed owns older-page pagination across relays: heads are never grouped as late-joiners,
  each relay's cursor comes from the last verified event before EOSE, older pages ask only the
  relay(s) at the newest cursor boundary without replacing head REQs, incoming pages sort
  chronologically, and limit 0 heads stay pageable instead of ending.

  # FR-003: 49124/transcript^1500 (2026-11-06), 48909/transcript^1357 (2026-11-02), 164/transcript^1490 (2026-09-14)
  @FR-003
  Scenario: Paging across relays asks only the relay at the boundary and sorts pages chronologically
    Given relay "a" stores notes by alice at times "500, 490, 100, 90"
    And relay "b" stores notes by alice at times "300, 290, 250, 240"
    When a feed opens over alice's notes on relays "a, b" with limit 2
    And all feed heads answer EOSE
    Then the feed eventually has events at times "500, 490, 300, 290"
    And the feed boundary is eventually 490
    When the feed loads 2 older events
    Then the feed eventually has events at times "500, 490, 300, 290, 100, 90"
    And the page requests sent are to relays "a"
    And all head REQs are still open
    And the feed boundary is eventually 290
    When the feed loads 2 older events
    Then the feed eventually has events at times "500, 490, 300, 290, 250, 240, 100, 90"
    And the page requests sent are to relays "a, b"

  # FR-003: 48909/transcript^1357 (2026-11-02), 48909/transcript^892 (2026-11-02)
  @FR-003
  Scenario: Feed heads are never grouped as late-joiners onto an existing subscription
    Given relay "a" stores notes by alice at times "110, 108, 106, 104"
    And another subscription over alice's notes on relay "a" with limit 2 has answered EOSE
    When a feed opens over alice's notes on relays "a" with limit 2
    And all feed heads answer EOSE
    And the feed loads 2 older events
    Then the feed eventually has events at times "110, 108, 106, 104"

  # FR-003: 49124/transcript^1445 (2026-11-06), 49124/transcript^1500 (2026-11-06)
  @FR-003
  Scenario: Visible row triggers pagination only when reaching the boundary
    Given relay "a" stores notes by alice at times "110, 108, 106, 104, 102"
    And relay "b" stores notes by alice at times "109, 107, 105, 103, 101"
    When a feed opens over alice's notes on relays "a, b" with limit 3
    And all feed heads answer EOSE
    Then the feed boundary is eventually 106
    When row at time 110 appears with page size 2
    Then no page requests have been sent after waiting
    When row at time 106 appears with page size 2
    Then the feed eventually has events at times "110, 109, 108, 107, 106, 105, 104, 102"
    And the page requests sent are to relays "a"

  # FR-004: 48909/transcript^1985 (2026-11-02)
  @FR-004
  Scenario: A live subscription with limit 0 stays pageable instead of reporting ended
    Given relay "a" stores notes by alice at times "110, 108"
    When a feed opens over alice's notes on relays "a" with limit 0
    And all feed heads answer EOSE
    When the feed loads 2 older events
    Then the feed eventually has events at times "110, 108"
