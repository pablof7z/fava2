Feature: Live filter mutations, positional deltas, and dynamic sources
  Mutating a shared Filter updates the feed in place without emptying loaded pages,
  Feed::changes() keeps incremental list copies in lockstep across all transitions, and a
  reactive SubscriptionSet merges added sources and releases removed ones while keeping
  unchanged sources and their pages.

  # FR-005: 48999/transcript^112, ^127, ^178 (2026-11-02)
  @FR-005
  Scenario: Mutating a live filter's kinds adds matching events and removes non-matching ones without resetting loaded pages
    Given relay "a" stores notes by alice at times "110, 108, 106, 104"
    And relay "a" stores a kind 30023 event by alice at time 109 with content "longform"
    When a feed opens with a shared filter for alice's kinds "1" on relay "a" with limit 2
    And all feed heads answer EOSE
    And the feed loads 2 older events
    Then the feed eventually has events at times "110, 108, 106, 104"
    When the shared filter kinds are changed to "1, 30023"
    Then the feed eventually has events at times "110, 109, 108, 106, 104"
    And the page requests sent are to relays "a"
    When the shared filter kinds are changed to "30023"
    Then the feed eventually has events at times "109"

  # FR-005: 48994/transcript^9 (2026-11-02), 14818/transcript^478 (2026-06-19)
  @FR-005
  Scenario: Changing a live filter's authors removes unfollowed events immediately
    Given relay "a" stores notes by alice at times "110, 106"
    And relay "a" stores notes by bob at times "109, 105"
    When a feed opens with a shared filter for authors "alice, bob" on relay "a"
    Then the feed eventually has events at times "110, 109, 106, 105"
    When the shared filter authors are changed to "bob"
    Then the feed eventually has events at times "109, 105"

  # FR-006: 49124/transcript^368 (2026-11-06)
  @FR-006
  Scenario: Positional deltas keep a mirror list synchronized across arrivals, deletions, replacements, and pages
    Given relay "a" stores notes by alice at times "100, 90, 80, 70"
    And relay "a" stores a kind 0 event by alice at time 95 with content "v1"
    When a feed opens over alice's kinds "1, 0" on relays "a" with limit 3
    And a positional delta listener is attached to the feed
    And all feed heads answer EOSE
    Then the delta mirror eventually matches the feed at times "100, 95, 90"
    When relay "a" pushes a live note by alice at time 110
    Then the delta mirror eventually matches the feed at times "110, 100, 95, 90"
    When alice deletes the note at time 100
    Then the delta mirror eventually matches the feed at times "110, 95, 90"
    When relay "a" pushes a kind 0 event by alice at time 98 with content "v2"
    Then the delta mirror eventually matches the feed at times "110, 98, 90"
    When the feed loads 2 older events
    Then the delta mirror eventually matches the feed at times "110, 98, 90, 80, 70"
    And the delta mirror has no duplicate event ids

  # FR-007: 50739/transcript^1668, ^1926, ^1939 (2026-11-09)
  @FR-007
  Scenario: Reactive source membership merges added sources and releases removed ones while keeping loaded pages
    Given relay "a" stores notes by alice at times "110, 100"
    And relay "b" stores notes by alice at times "105, 95"
    And discovery relay selects relays "a" at time 10
    When a reactive feed opens from discovery with limit 1 per source
    And all feed heads answer EOSE
    Then the feed eventually has events at times "110"
    When the feed loads 1 older event
    Then the feed eventually has events at times "110, 100"
    When discovery relay selects relays "a, b" at time 20
    Then the feed eventually has events at times "110, 105, 100"
    When discovery relay selects relays "b" at time 30
    Then the feed eventually has events at times "105"
