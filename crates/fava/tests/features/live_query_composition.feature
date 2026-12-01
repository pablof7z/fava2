Feature: LiveQuery set composition, sorted Seen tallies, and meeting-point consistency
  LiveQuery composes live value sets with without, intersect, union, and intersect_by,
  sorts mapped values with Seen event counts and timestamps, and holds consistent sets
  at meeting points when a shared live input switches accounts.

  Scenario: LiveQuery supports without, intersect, union, and intersect_by
    Given a fresh Fava instance
    And cached kind 10000 list by alice tagging pubkeys "bob,carol"
    And cached kind 10001 list by alice tagging pubkeys "carol,dave"
    And cached kind 10002 list by alice tagging pubkeys "dave"
    When LiveQuery set operations run over alice's lists
    Then the "without" result is "bob"
    And the "intersect" result is "carol"
    And the "union" result is "bob,carol,dave"
    And the "intersect_by" result for "carol" is "carol"

  Scenario: Sorted flat_map orders values by event count and newest timestamp with Seen facts
    Given a fresh Fava instance
    And cached kind 6 event by alice at timestamp 100 tagging pubkeys "bob"
    And cached kind 6 event by bob at timestamp 200 tagging pubkeys "bob"
    And cached kind 6 event by carol at timestamp 300 tagging pubkeys "carol"
    When sorted queries over kind 6 public_keys start by count and by newest
    Then the count-sorted result is "bob:2:200,carol:1:300"
    And the newest-sorted result is "carol:1:300,bob:2:200"

  Scenario: Switching accounts at a meeting point holds until both parts reflect the new account
    Given a fresh Fava instance
    And cached kind 10000 list by alice tagging pubkeys "bob,carol"
    And cached kind 10001 list by alice tagging pubkeys "bob"
    And cached kind 10000 list by bob tagging pubkeys "carol,dave"
    And cached kind 10001 list by bob tagging pubkeys "carol"
    When alice logs in read-only
    And a composed query for current_pubkey's kind 10000 without kind 10001 starts
    Then the composed query holds "carol"
    When bob logs in read-only
    Then the composed query holds "dave"
    And every observed composed query state was either "carol" or "dave"
