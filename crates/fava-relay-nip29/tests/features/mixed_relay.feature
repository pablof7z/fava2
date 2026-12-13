Feature: Mixed-relay composition with NIP-29 alongside non-group Nostr events
  As a relay operator running Nip29Relay on a general-purpose mixed relay
  I want ordinary non-group events and non-group NIP-09 deletions to coexist with NIP-29 groups
  while group events, relay state, and un-#h management events stay protected without existence oracles

  Scenario: Mixed relay allows kind 0, 10009, and non-group kind 5 alongside NIP-29 while rejecting un-#h 9000
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "pizza" via 9007 at time 1000
    Then peer "alice" receives OK true with empty message for the last event
    When peer "alice" publishes kind 0 event "alice-prof" without an h tag at time 1001
    Then peer "alice" receives OK true with empty message for "alice-prof"
    When peer "alice" publishes kind 10009 event "alice-list" without an h tag at time 1002
    Then peer "alice" receives OK true with empty message for "alice-list"
    When peer "alice" publishes kind 1 event "ordinary-note" without an h tag at time 1003
    Then peer "alice" receives OK true with empty message for "ordinary-note"
    When peer "bob" connects without authenticating
    And peer "bob" queries kind 0 in sub "bob-k0"
    Then peer "bob" receives event "alice-prof" on sub "bob-k0"
    When peer "bob" queries kind 10009 in sub "bob-k10009"
    Then peer "bob" receives event "alice-list" on sub "bob-k10009"
    When peer "alice" publishes NIP-09 kind 5 "del-ordinary" targeting "ordinary-note" at time 1004
    Then peer "alice" receives OK true with empty message for "del-ordinary"
    When peer "alice" republishes event "ordinary-note"
    Then peer "alice" receives OK false with prefix "blocked:" for "ordinary-note"
    When peer "alice" submits kind 9000 without an h tag putting "bob" at time 1005
    Then peer "alice" receives OK false with exact message "invalid: missing h tag" for the last event

  Scenario: Mixed relay rejects kind 5 targeting own #h event via e or a tag and avoids hidden group oracle
    Given a running NIP-29 relay with NIP-42 auth
    When peer "alice" connects, authenticates, and creates group "stealth" via 9007 at time 2000
    And peer "alice" submits 9002 making "stealth" hidden and private at time 2001
    And peer "alice" publishes kind 9 note "stealth-msg" in "stealth" at time 2002
    Then peer "alice" receives OK true with empty message for "stealth-msg"
    When peer "alice" publishes addressable kind 30023 event "stealth-art" with d tag "post-1" in "stealth" at time 2003
    Then peer "alice" receives OK true with empty message for "stealth-art"
    When peer "alice" publishes NIP-09 kind 5 "del-e" targeting "stealth-msg" at time 2004
    Then peer "alice" receives OK false with exact message "restricted: use kind 9005 to delete group events" for "del-e"
    When peer "alice" publishes NIP-09 kind 5 "del-a" targeting coordinate of "stealth-art" at time 2005
    Then peer "alice" receives OK false with exact message "restricted: use kind 9005 to delete group events" for "del-a"
    When peer "bob" connects and authenticates
    And peer "bob" publishes NIP-09 kind 5 "bob-probe-hidden" targeting "stealth-msg" at time 2006
    And peer "bob" publishes NIP-09 kind 5 "bob-probe-missing" targeting nonexistent event at time 2006
    Then "bob-probe-hidden" and "bob-probe-missing" received identical OK responses
    When peer "bob" publishes NIP-09 kind 5 "bob-39000-hidden" targeting 39000 coordinate for "stealth" at time 2007
    And peer "bob" publishes NIP-09 kind 5 "bob-39000-missing" targeting 39000 coordinate for "does-not-exist" at time 2007
    Then "bob-39000-hidden" and "bob-39000-missing" failed with identical restricted message
    When peer "alice" queries #h "stealth" in sub "alice-check"
    Then peer "alice" receives event "stealth-msg" on sub "alice-check"
    And peer "alice" receives event "stealth-art" on sub "alice-check"
