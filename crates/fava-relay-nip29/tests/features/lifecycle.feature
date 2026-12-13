Feature: NIP-29 group lifecycle, management actions, monotonic emission, and persistence
  As a relay operator running Nip29Relay over fava-relay-server
  I want all 10 management kinds (9000-9022), state events (39000-39005), 9005/9008 deletions,
  monotonic timestamps, and SQLite restart recovery to operate reliably end to end

  Scenario: NIP-11 advertises NIP-29 and Nip29Relay clones share live group state
    Given a running NIP-29 relay with NIP-11 info named "Pizza Relay" and NIP-42 auth
    When an HTTP client requests NIP-11 metadata
    Then the NIP-11 supported NIPs include "1,9,11,29,40,42"
    When peer "alice" connects, authenticates, and creates group "pizza" via 9007 at time 1000
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" with member "alice" holding roles "admin"
    And a cloned Nip29Relay handle also sees group "pizza" with member "alice"

  Scenario: Full lifecycle across all 10 management kinds with monotonic same-second timestamps
    Given a running NIP-29 relay without auth
    And peer "watcher" connects and subscribes "state-sub" to relay state kinds
    When peer "alice" connects and creates group "pizza" via 9007 at time 2000
    Then peer "alice" receives OK true with empty message for the last event
    And peer "watcher" receives state events "39000,39001,39002,39003" for "pizza"
    When peer "alice" submits 9000 putting "bob" with roles ",moderator,,admin,moderator" in "pizza" at time 2000
    Then peer "alice" receives OK true with empty message for the last event
    And the latest relay state for "pizza" kind 39001 has created_at strictly greater than 2000
    And the relay inspection shows member "bob" in "pizza" holding roles "moderator,admin"
    When peer "alice" submits 9002 replacing metadata on "pizza" with name "Pizza Club" and child "slices" at time 2000
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" named "Pizza Club" with children "slices"
    When peer "alice" publishes kind 9 note "pinned-msg" in "pizza" at time 2001
    Then peer "alice" receives OK true with empty message for "pinned-msg"
    When peer "alice" submits 9010 pinning "pinned-msg" with a relay hint in "pizza" at time 2001
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" has 1 pins
    When peer "carol" connects and submits 9021 join request for "pizza" at time 2002
    Then peer "carol" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" has member "carol"
    When peer "carol" submits 9022 leave request for "pizza" at time 2003
    Then peer "carol" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" does not have member "carol"
    When peer "alice" submits 9001 removing "bob" from "pizza" at time 2004
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" does not have member "bob"

  Scenario: Client-submitted 39000-39005, NIP-09 kind 5, missing h tags, and duplicate 9007 are rejected cleanly
    Given a running dedicated NIP-29 relay requiring group events without auth
    When peer "alice" connects and creates group "pizza" via 9007 labeled "create-1" at time 3000
    Then peer "alice" receives OK true with empty message for "create-1"
    When peer "alice" republishes event "create-1"
    Then peer "alice" receives OK true with prefix "duplicate:" for "create-1"
    When peer "bob" connects and creates group "pizza" via 9007 labeled "create-dup" at time 3001
    Then peer "bob" receives OK false with prefix "duplicate:" for "create-dup"
    And the relay inspection shows group "pizza" with member "alice" holding roles "admin"
    When peer "alice" publishes a client-authored kind 39000 event for "pizza" at time 3002
    Then peer "alice" receives OK false with prefix "restricted:" for the last event
    When peer "alice" publishes a NIP-09 kind 5 event targeting "create-1" at time 3003
    Then peer "alice" receives OK false with exact message "restricted: use kind 9005 to delete group events" for the last event
    When peer "alice" publishes a kind 1 note without an h tag at time 3004
    Then peer "alice" receives OK false with prefix "invalid:" for the last event
    When peer "alice" publishes a multi-group 9002 event targeting "pizza,pasta" at time 3005
    Then peer "alice" receives OK false with prefix "invalid:" for the last event

  Scenario: 9005 enforces group isolation, prunes pins, and revokes 9009 invites
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "pizza" via 9007 at time 4000
    And peer "bob" connects and creates group "pasta" via 9007 at time 4000
    And peer "alice" publishes kind 9 note "pizza-msg" in "pizza" at time 4001
    And peer "bob" publishes kind 9 note "pasta-msg" in "pasta" at time 4001
    And peer "alice" submits 9002 making "pizza" closed at time 4002
    And peer "alice" submits 9009 invite "inv-1" with code "secret-1" in "pizza" at time 4003
    And peer "alice" submits 9010 pinning "pizza-msg" in "pizza" at time 4004
    Then peer "alice" receives OK true with empty message for the last event
    When peer "alice" submits 9005 in "pizza" targeting "pasta-msg" at time 4005
    Then peer "alice" receives OK false with prefix "restricted:" for the last event
    When peer "alice" submits 9005 in "pizza" targeting the 39000 metadata event of "pizza" at time 4006
    Then peer "alice" receives OK false with prefix "restricted:" for the last event
    When peer "alice" submits 9005 in "pizza" targeting "pizza-msg" at time 4007
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" has 0 pins
    When peer "alice" republishes event "pizza-msg"
    Then peer "alice" receives OK false with prefix "blocked:" for "pizza-msg"
    When peer "alice" submits 9005 in "pizza" targeting "inv-1" at time 4008
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "pizza" does not have active invite "secret-1"

  Scenario: 9008 deletes group safely, keeps idempotent retry, and allows 9007 recreate with higher watermark
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "pizza" via 9007 labeled "orig-create" at time 5000
    And peer "alice" submits 9002 making "pizza" private at time 5000
    And peer "alice" submits 9009 invite "inv-del" with code "join-me" in "pizza" at time 5000
    And peer "alice" publishes kind 9 note "secret-note" in "pizza" at time 5000
    And peer "alice" deletes group "pizza" via 9008 labeled "del-group" at time 5000
    Then peer "alice" receives OK true with empty message for "del-group"
    And the relay inspection shows group "pizza" does not exist
    When peer "alice" republishes event "del-group"
    Then peer "alice" receives OK true with prefix "duplicate:" for "del-group"
    When peer "alice" republishes event "secret-note"
    Then peer "alice" receives OK false with prefix "restricted:" for "secret-note"
    When peer "alice" republishes event "orig-create"
    Then peer "alice" receives OK false with prefix "blocked:" for "orig-create"
    When peer "bob" connects and creates group "pizza" via 9007 labeled "recreate" at time 5000
    Then peer "bob" receives OK true with empty message for "recreate"
    And the latest relay state for "pizza" kind 39000 has created_at strictly greater than 5000
    When peer "alice" republishes event "secret-note"
    Then peer "alice" receives OK false with prefix "blocked:" for "secret-note"

  Scenario: SQLite restart recovery restores groups, metadata, roles, members, pins, invites, and watermarks
    Given a running NIP-29 relay backed by SQLite without auth
    When peer "alice" connects and creates group "alpha" via 9007 at time 6000
    And peer "alice" submits 9000 putting "bob" with roles "moderator" in "alpha" at time 6001
    And peer "alice" submits 9002 replacing metadata on "alpha" with name "Alpha Room" and child "sub-alpha" at time 6002
    And peer "alice" publishes kind 9 note "alpha-pin" in "alpha" at time 6003
    And peer "alice" submits 9010 pinning "alpha-pin" in "alpha" at time 6004
    And peer "alice" submits 9009 invite "alpha-inv" with code "alpha-code" in "alpha" at time 6005
    And peer "alice" creates group "beta" via 9007 at time 6006
    And peer "alice" deletes group "beta" via 9008 at time 6007
    And the SQLite NIP-29 relay is restarted
    Then the relay inspection shows group "alpha" named "Alpha Room" with children "sub-alpha"
    And the relay inspection shows member "bob" in "alpha" holding roles "moderator"
    And the relay inspection shows group "alpha" has 1 pins
    And the relay inspection shows group "alpha" has active invite "alpha-code"
    And the relay inspection shows group "beta" does not exist
    When peer "carol" connects and creates group "beta" via 9007 at time 6006
    Then peer "carol" receives OK true with empty message for the last event
    And the latest relay state for "beta" kind 39000 has created_at strictly greater than 6006
