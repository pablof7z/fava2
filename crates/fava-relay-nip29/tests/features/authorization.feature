Feature: NIP-29 custom roles, action authorizers, and concurrent mutation serialization
  As a relay developer customizing NIP-29 governance
  I want custom roles, custom ActionAuthorizer implementations, and serialized concurrent writes
  to enforce deterministic rules without races

  Scenario: Custom default_roles and creator_roles govern group creation and member promotion
    Given a running NIP-29 relay with custom roles "owner,helper" and creator roles "owner" allowing "owner"
    When peer "alice" connects and creates group "guild" via 9007 at time 1000
    Then peer "alice" receives OK true with empty message for the last event
    And the relay inspection shows group "guild" with member "alice" holding roles "owner"
    When peer "alice" submits 9000 putting "bob" with roles "helper" in "guild" at time 1001
    Then peer "alice" receives OK true with empty message for the last event
    When peer "alice" submits 9000 putting "bob" with roles "admin" in "guild" at time 1002
    Then peer "alice" receives OK false with prefix "invalid:" for the last event

  Scenario: Moderator role under DefaultAuthorizer can delete events and remove non-admins but not admins or metadata
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "modroom" via 9007 at time 1500
    And peer "alice" submits 9000 putting "mod" with roles "moderator" in "modroom" at time 1501
    And peer "alice" submits 9000 putting "member" with roles "" in "modroom" at time 1502
    And peer "member" connects and publishes kind 9 note "spam" in "modroom" at time 1503
    Then peer "member" receives OK true with empty message for "spam"
    When peer "mod" connects and submits 9005 in "modroom" targeting "spam" at time 1504
    Then peer "mod" receives OK true with empty message for the last event
    When peer "mod" submits 9001 removing "member" from "modroom" at time 1505
    Then peer "mod" receives OK true with empty message for the last event
    When peer "mod" submits 9001 removing "alice" from "modroom" at time 1506
    Then peer "mod" receives OK false with prefix "restricted:" for the last event
    When peer "mod" submits 9002 making "modroom" private at time 1507
    Then peer "mod" receives OK false with prefix "restricted:" for the last event

  Scenario: Custom ActionAuthorizer trait and closure inspecting ctx.event and allow_action predicate enforce rules
    Given a running NIP-29 relay requiring content "approved" for group creation via custom ActionAuthorizer struct
    When peer "alice" connects and creates group "struct-gated" via 9007 with content "nope" at time 1900
    Then peer "alice" receives OK false with prefix "restricted:" for the last event
    When peer "alice" creates group "struct-gated" via 9007 with content "approved" at time 1901
    Then peer "alice" receives OK true with empty message for the last event
    Given a running NIP-29 relay requiring content "approved" for group creation via ActionAuthorizer closure
    When peer "alice" connects and creates group "gated" via 9007 with content "nope" at time 2000
    Then peer "alice" receives OK false with prefix "restricted:" for the last event
    When peer "alice" creates group "gated" via 9007 with content "approved" at time 2001
    Then peer "alice" receives OK true with empty message for the last event
    Given a running NIP-29 relay using allow_action allowing only "alice"
    When peer "bob" connects and creates group "bob-try" via 9007 at time 2002
    Then peer "bob" receives OK false with exact message "restricted: action not allowed" for the last event
    When peer "alice" connects and creates group "alice-ok" via 9007 at time 2003
    Then peer "alice" receives OK true with empty message for the last event

  Scenario: Concurrent 9007 create-group races admit exactly one winner
    Given a running NIP-29 relay without auth
    When peers "alice" and "bob" concurrently submit 9007 for group "race-room" at time 3000
    Then exactly 1 concurrent action succeeded and 1 failed with prefix "duplicate:"
    And the relay inspection shows group "race-room" has exactly 1 member

  Scenario: Concurrent 9001 admin removal and 9002 metadata edit serialize deterministically
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "race-mod" via 9007 at time 4000
    And peer "alice" submits 9000 putting "bob" with roles "admin" in "race-mod" at time 4001
    Then peer "alice" receives OK true with empty message for the last event
    When "alice" submits 9001 removing "bob" concurrently with "bob" submitting 9002 editing "race-mod" name to "By Bob" at time 4002
    Then the 9001 removal succeeded and group "race-mod" state matches the serialized outcome
