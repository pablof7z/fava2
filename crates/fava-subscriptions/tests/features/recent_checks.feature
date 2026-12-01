Feature: Recent relay checks and accepted_staleness narrowing
  Releasing a REQ that reached EOSE records a per-relay replaceable-address check in an in-memory
  LRU cache. Subscriptions with accepted_staleness narrow per-relay filters, skip fully covered
  relays via on_skipped, and never split mixed or non-replaceable filters.

  # FR-009: 48860/transcript^81, ^124 (2026-10-28/29)
  @FR-009
  Scenario: accepted_staleness narrows each relay independently using recent EOSE checks
    Given paused time
    And a streaming router mapping authors to relays
      | alice | r1    |
      | bob   | r1,r2 |
      | carol | r1,r3 |
    When carol is checked through EOSE on relays "r1,r3" for kind 0
    And time advances by 86390 seconds
    And alice is checked through EOSE on relays "r1" for kind 0
    And time advances by 10 seconds
    And a subscription opens for kind 0 authors "alice,bob,carol" with accepted_staleness 3600 seconds
    Then the active requests ask relays "r1,r2,r3"
    And relay "r1" is asked for kind 0 authors "bob,carol"
    And relay "r2" is asked for kind 0 authors "bob"
    And relay "r3" is asked for kind 0 authors "carol"
    When a second subscription opens for kind 0 authors "alice,bob,carol" with default scope
    Then the second subscription asks relay "r1" for kind 0 authors "alice,bob,carol"

  # FR-009: 48860/transcript^9 (2026-10-28), 48909/transcript^1140, ^1268 (2026-11-02)
  @FR-009
  Scenario: Only a closed REQ after EOSE records a check, covered relays fire on_skipped, and aged checks re-query
    Given paused time
    And silent relays
    When a subscription on exclusive relays "r1" for kind 0 authors "alice" closes before EOSE
    And a listening subscription opens on exclusive relays "r1" for kind 0 authors "alice" with accepted_staleness 3600 seconds
    Then the active requests ask relays "r1"
    And the hooks have heard no skips
    When relays answer immediately
    And alice is checked through EOSE on relays "r1" for kind 0
    And a listening subscription opens on exclusive relays "r1" for kind 0 authors "alice" with accepted_staleness 3600 seconds
    Then the active requests are empty
    And the hooks have heard skipped for "r1"
    When time advances by 3601 seconds
    And a listening subscription opens on exclusive relays "r1" for kind 0 authors "alice" with accepted_staleness 3600 seconds
    Then the active requests ask relays "r1"
    And the hooks have heard no skips

  # FR-010: 48860/transcript^98, ^115, ^124, ^180 (2026-10-29)
  @FR-010
  Scenario: Mixed, non-replaceable, and untagged addressable filters are never split
    Given paused time
    When alice is checked through EOSE on relays "r1" for kind 0
    And alice is checked through EOSE on relays "r1" for addressable kind 30023 identifier "post-1"
    And a subscription opens on exclusive relays "r1" for kinds "0,1" authors "alice" with accepted_staleness 3600 seconds
    Then relay "r1" is asked for kinds "0,1" authors "alice"
    When a subscription opens on exclusive relays "r1" for kind 1 authors "alice" with accepted_staleness 3600 seconds
    Then relay "r1" is asked for kind 1 authors "alice"
    When a subscription opens on exclusive relays "r1" for kind 30023 authors "alice" with accepted_staleness 3600 seconds
    Then relay "r1" is asked for kind 30023 authors "alice"

  # FR-009: 48860/transcript^98, ^180 (2026-10-29)
  @FR-009
  Scenario: Addressable checks key by #d identifier and configurable LRU capacity evicts the oldest entry
    Given paused time
    And recent check capacity is set to 2
    When alice is checked through EOSE on relays "r1" for kind 0
    And bob is checked through EOSE on relays "r1" for kind 0
    And carol is checked through EOSE on relays "r1" for kind 0
    And a subscription opens on exclusive relays "r1" for kind 0 authors "alice,bob,carol" with accepted_staleness 3600 seconds
    Then relay "r1" is asked for kind 0 authors "alice"
    When alice is checked through EOSE on relays "r1" for addressable kind 30023 identifier "post-1"
    And a listening subscription opens on exclusive relays "r1" for addressable kind 30023 identifier "post-1" authors "alice" with accepted_staleness 3600 seconds
    Then the active requests are empty
    And the hooks have heard skipped for "r1"
    When a listening subscription opens on exclusive relays "r1" for addressable kind 30023 identifier "post-2" authors "alice" with accepted_staleness 3600 seconds
    Then the active requests ask relays "r1"
    And the hooks have heard no skips
