Feature: Custom write and read policies around shared Nostr mechanics
  As a relay builder writing a Khatru-style custom relay
  I want custom on_write, on_req, and can_read_event hooks to govern admission and visibility

  Scenario: Custom on_write policy rejects disallowed authors and accepts allowed authors
    Given a running relay allowing writes only from "alice"
    And peer "watcher" connects and subscribes "all" to kind 1
    When peer "bob" connects and publishes a signed kind 1 note "bob-note" at time 100
    Then peer "bob" receives OK false with prefix "restricted:" for "bob-note"
    And peer "watcher" receives no further event on subscription "all"
    And the relay store contains 0 events
    When peer "alice" connects and publishes a signed kind 1 note "alice-note" at time 101
    Then peer "alice" receives OK true with empty message for "alice-note"
    And peer "watcher" receives event "alice-note" on subscription "all"

  Scenario: Custom on_req policy rejects disallowed subscriptions with CLOSED
    Given a running relay that rejects kind 4 subscriptions with "restricted: DMs disabled"
    When peer "alice" connects and sends REQ "dm-sub" for kind 4
    Then peer "alice" receives CLOSED for "dm-sub" with prefix "restricted:"

  Scenario: Custom can_read_event policy hides restricted kinds in both backfill and live delivery
    Given a running relay hiding kind 1059 events from unauthenticated peers
    When peer "alice" connects and publishes a signed kind 1 note "public1" at time 100
    And peer "alice" publishes a signed kind 1059 event "secret1" at time 101
    Then peer "alice" receives OK true with empty message for "public1"
    And peer "alice" receives OK true with empty message for "secret1"
    When peer "bob" connects and subscribes "feed" to all kinds
    Then peer "bob" receives historical events "public1" on subscription "feed"
    When peer "alice" publishes a signed kind 1059 event "secret2" at time 102
    And peer "alice" publishes a signed kind 1 note "public2" at time 103
    Then peer "alice" receives OK true with empty message for "secret2"
    And peer "alice" receives OK true with empty message for "public2"
    And peer "bob" receives event "public2" on subscription "feed"
    And peer "bob" receives no further event on subscription "feed"
