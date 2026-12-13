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

  Scenario: on_stored returning WriteEffects commits, deletes, and broadcasts emitted events before OK true
    Given a running relay with a write-effects policy
    When peer "alice" connects and publishes a signed kind 1 note "victim-hard" at time 100
    And peer "alice" publishes a signed kind 1 note "victim-tomb" at time 101
    Then peer "alice" receives OK true with empty message for "victim-hard"
    And peer "alice" receives OK true with empty message for "victim-tomb"
    When peer "watcher" connects and subscribes "all" to all kinds
    And peer "alice" subscribes "self-sub" to all kinds
    And peer "alice" publishes write-effects trigger "trigger" hard-deleting "victim-hard" and tombstoning "victim-tomb" at time 102
    Then peer "alice" receives events "trigger,emitted-note,emitted-ephem" on "self-sub" before OK true for "trigger"
    And peer "watcher" receives event "trigger" on subscription "all"
    And peer "watcher" receives event "emitted-note" on subscription "all"
    And peer "watcher" receives event "emitted-ephem" on subscription "all"
    When peer "bob" connects and queries by id for "victim-hard"
    Then peer "bob" receives historical events ""
    When peer "bob" queries by id for "victim-tomb"
    Then peer "bob" receives historical events ""
    When peer "bob" queries kind 1 with limit 10
    Then peer "bob" receives historical events "emitted-note,trigger"
    When peer "alice" republishes event "victim-tomb"
    Then peer "alice" receives OK false with prefix "blocked:" for "victim-tomb"
    When peer "alice" republishes event "victim-hard"
    Then peer "alice" receives OK true with empty message for "victim-hard"

  Scenario: Fallible on_stored returning Err aborts commit and broadcast and replies OK false
    Given a running relay with a write-effects policy
    And peer "watcher" connects and subscribes "all" to kind 1
    When peer "alice" connects and publishes a signed kind 1 note "abort-on-stored" at time 100
    Then peer "alice" receives OK false with prefix "restricted:" for "abort-on-stored"
    And peer "watcher" receives no further event on subscription "all"
    And the relay store contains 0 events

  Scenario: on_stored is skipped for duplicate, expired, and superseded events
    Given a running relay with a write-effects policy
    When peer "alice" connects and publishes a signed kind 0 profile "rep-v2" at time 200
    Then peer "alice" receives OK true with empty message for "rep-v2"
    And on_stored was called 1 times
    When peer "alice" republishes event "rep-v2"
    Then peer "alice" receives OK true with prefix "duplicate:" for "rep-v2"
    And on_stored was called 1 times
    When peer "alice" publishes a signed kind 0 profile "rep-v1" at time 100
    Then peer "alice" receives OK false with prefix "invalid:" for "rep-v1"
    And on_stored was called 1 times
    When peer "alice" connects and publishes an already-expired kind 1 note "exp-skip" at time 150
    Then peer "alice" receives OK false with prefix "invalid:" for "exp-skip"
    And on_stored was called 1 times

  Scenario: Concurrent stored writes serialize on_write and on_stored under the admission lock
    Given a running relay with a serialized quota policy allowing 1 stored write
    When peers "alice" and "bob" concurrently publish signed kind 1 notes "race-a" and "race-b" at time 100
    Then exactly 1 concurrent write succeeded and 1 failed with prefix "restricted:"
    And no concurrent stored on_write or on_stored overlap occurred
    And the relay store contains 1 events

  Scenario: Ephemeral events bypass the admission lock while a stored event is inside on_stored
    Given a running relay with a gated on_stored policy
    When peer "alice" connects and sends a stored kind 1 note "gated-stored" without waiting for OK
    And peer "bob" connects and publishes a signed kind 20001 event "fast-ephem" at time 100
    Then peer "bob" receives OK true with empty message for "fast-ephem"
    When the gated on_stored hook is released
    Then peer "alice" receives OK true with empty message for "gated-stored"

  Scenario: RelayPolicy supported_nips merges into NIP-11 even when RelayInfo supported_nips is empty
    Given a running relay with empty NIP-11 supported_nips named "Extensible Relay" and policy NIPs "50,11,77"
    When an HTTP client sends GET with Accept "application/nostr+json"
    Then the HTTP response has status 200
    And the NIP-11 JSON has name "Extensible Relay" and supported NIPs "1,9,11,40,50,77"
