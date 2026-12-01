Feature: Dynamic live filter updates and open observation peeking
  An observation follows live filter updates in place, preserving still-matching held events while
  adding new matches and removing non-matches in one change, stops delivering when closed, and is
  counted by FavaObservations::open() until closed or dropped.

  # FR-007: 48994/transcript^164,^186 (2026-11-02), 48999/transcript^112 (2026-11-02)
  @FR-007
  Scenario: Updating a live filter preserves still-matching held events, swaps non-matches, and stops on close
    Given Alice's kind-1 note "n1" exists at time 10
    And Alice's kind-30023 event "a1" exists at time 20
    And Alice's kind-0 event "p1" exists at time 30
    When I open live-filter observation "feed" for kinds "1"
    Then observation "feed" holds "n1"
    When live filter for "feed" updates to kinds "1,30023"
    Then observation "feed"'s last change added only "a1" and removed nothing
    And observation "feed" holds "n1,a1"
    When live filter for "feed" updates to kinds "0"
    Then observation "feed"'s last change added only "p1" and removed "n1,a1"
    And observation "feed" holds "p1"
    When I close observation "feed"
    And Alice's kind-0 event "p2" arrives at time 40
    Then observation "feed" still has received 3 changes

  # FR-008: 49079/transcript^342 (2026-11-02), 49079/transcript^492 (2026-11-06)
  @FR-008
  Scenario: Peeking at open observations reflects opened, closed, and dropped handles
    Given a fresh fava-observations registry
    Then the open observation count is 0
    When I open observation "first" for kind 1
    And I open observation "second" for kind 1
    Then the open observation count is 2
    When I close observation "first"
    Then the open observation count is 1
    When I drop observation "second"
    Then the open observation count is 0
