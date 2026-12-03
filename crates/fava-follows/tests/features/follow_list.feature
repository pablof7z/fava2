Feature: Reading and editing NIP-02 follow lists
  fava-follows decodes kind-3 contact lists permissively via followed_keys and edits them via
  FollowList on top of fava-nip51 and EventBuilderExt, preserving relay hints, petnames, malformed or
  unknown tags, tag order, and event content.

  # FR-001, FR-002: 17748/transcript^2017 (2026-08-14), 1911/transcript^2694 (2026-08-24), 48997/transcript^572 (2026-11-02)
  @FR-001 @FR-002
  Scenario: Creating the first follow list from scratch
    Given an empty follow list
    When the follow list follows bob
    And the follow list follows carol
    And the follow list creation time is set to 1000
    And the follow list is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 3
    And the finalized event has creation time 1000
    And the finalized event has empty content
    And the finalized event's tags are
      | ["p", "{bob}"]   |
      | ["p", "{carol}"] |
    And reading followed keys from the finalized event returns "bob, carol"

  # FR-003, FR-004: 6f0b5ae4 L2351 (2026-09-03), 1153/transcript^5617 (2026-09-04)
  @FR-003 @FR-004
  Scenario: Following on an existing kind-3 preserves petnames, relay hints, unknown tags, and content
    Given an existing event of kind 3 by alice at creation time 1000 with content "I like fruit" and tags
      | ["p", "{bob}", "wss://relay1.example", "bobby"] |
      | ["chocolate is nice!"]                          |
      | ["p", "relay1.com"]                             |
      | ["p", "{carol}"]                                |
    Then reading followed keys from the existing event returns "bob, carol"
    When a follow list starts from that event
    And the follow list follows dave
    And the follow list is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 3
    And the finalized event has a different id and creation time from the existing event
    And the finalized event has content "I like fruit"
    And the finalized event's tags are
      | ["p", "{bob}", "wss://relay1.example", "bobby"] |
      | ["chocolate is nice!"]                          |
      | ["p", "relay1.com"]                             |
      | ["p", "{carol}"]                                |
      | ["p", "{dave}"]                                 |

  # FR-003, FR-004: 6f0b5ae4 L2351 (2026-09-03), 17599/transcript^288 (2026-08-12)
  @FR-003 @FR-004
  Scenario: Unfollowing removes hinted and petnamed rows while preserving unrelated tags and content
    Given an existing event of kind 3 by alice at creation time 1000 with content "I like fruit" and tags
      | ["p", "{bob}", "wss://relay1.example", "bobby"]   |
      | ["chocolate is nice!"]                            |
      | ["p", "relay1.com"]                               |
      | ["p", "{carol}", "wss://relay2.example", "carrie"] |
    When a follow list starts from that event
    And the follow list unfollows bob
    And the follow list is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 3
    And the finalized event has content "I like fruit"
    And the finalized event's tags are
      | ["chocolate is nice!"]                            |
      | ["p", "relay1.com"]                               |
      | ["p", "{carol}", "wss://relay2.example", "carrie"] |
    And reading followed keys from the finalized event returns "carol"

  # FR-002, FR-003: 6f0b5ae4 L2351 (2026-09-03), 48997/transcript^572 (2026-11-02)
  @FR-002 @FR-003
  Scenario: Following an already-followed key keeps its existing hint and petname untouched
    Given an existing event of kind 3 by alice at creation time 1000 with content "notes" and tags
      | ["p", "{bob}", "wss://relay1.example", "bobby"] |
    When a follow list starts from that event
    And the follow list follows bob
    And the follow list follows carol
    And the follow list is finalized for alice
    Then finalizing succeeds
    And the finalized event has content "notes"
    And the finalized event's tags are
      | ["p", "{bob}", "wss://relay1.example", "bobby"] |
      | ["p", "{carol}"]                                |

  # FR-004: 6f0b5ae4 L2351 (2026-09-03), 1911/transcript^448 (2026-08-23)
  @FR-004
  Scenario: Non-kind-3 events yield no followed keys
    Given an existing event of kind 1 by alice at creation time 1000 with content "hello" and tags
      | ["p", "{bob}"] |
    Then reading followed keys from the existing event returns ""
