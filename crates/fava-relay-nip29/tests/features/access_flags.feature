Feature: NIP-29 distinct access flags, zero existence oracles, supported_kinds, and previous tags
  As a relay operator enforcing NIP-29 privacy and write restrictions
  I want private, restricted, hidden, closed, supported_kinds, and previous tags
  to enforce only their own rules without leaking hidden groups

  Scenario: private flag gates #h backfill and live delivery via NIP-42 while leaving metadata readable
    Given a running NIP-29 relay with NIP-42 auth
    When peer "alice" connects, authenticates, and creates group "priv" via 9007 at time 1000
    And peer "alice" submits 9002 making "priv" private at time 1001
    And peer "alice" publishes kind 9 note "priv-hist" in "priv" at time 1002
    And peer "bob" connects without authenticating
    And peer "bob" sends REQ "priv-h" for #h "priv"
    Then peer "bob" receives CLOSED for "priv-h" with prefix "auth-required:"
    When peer "bob" authenticates via NIP-42
    And peer "bob" sends REQ "priv-h2" for #h "priv"
    Then peer "bob" receives CLOSED for "priv-h2" with prefix "restricted:"
    When peer "bob" queries 39000 metadata for "priv" in sub "meta-sub"
    Then peer "bob" receives 1 event on sub "meta-sub"
    When peer "bob" subscribes "mixed" to all kinds
    Then peer "bob" receives 0 kind 9 events on sub "mixed"
    When peer "alice" submits 9000 putting "bob" with roles "" in "priv" at time 1003
    And peer "carol" connects, authenticates, and subscribes "carol-sub" for #h "priv"
    Then peer "carol" receives CLOSED for "carol-sub" with prefix "restricted:"
    When peer "bob" queries #h "priv" in sub "bob-priv"
    Then peer "bob" receives event "priv-hist" on sub "bob-priv"
    When peer "alice" publishes kind 9 note "priv-live" in "priv" at time 1004
    Then peer "bob" receives live event "priv-live" on sub "bob-priv"

  Scenario: hidden flag suppresses 39000-39005 and management events without existence oracles
    Given a running NIP-29 relay with NIP-42 auth
    When peer "alice" connects, authenticates, and creates group "stealth" via 9007 at time 2000
    And peer "alice" submits 9002 making "stealth" hidden and private at time 2001
    And peer "watcher" connects without authenticating and subscribes "watch-all" to all kinds
    And peer "alice" submits 9002 making "stealth" hidden, private, and restricted with supported_kinds "9" at time 2002
    And peer "alice" publishes kind 9 note "stealth-note" in "stealth" at time 2003
    Then peer "watcher" receives no hidden state or management events for "stealth" on sub "watch-all"
    When peer "stranger" connects and authenticates
    And peer "stranger" queries #h "stealth" in sub "probe-stealth"
    Then peer "stranger" receives 0 events and EOSE on sub "probe-stealth"
    When peer "stranger" queries 39000 metadata for "stealth" in sub "probe-meta"
    Then peer "stranger" receives 0 events and EOSE on sub "probe-meta"
    When peer "stranger" submits 9000 putting "stranger" with roles "bogus" in "stealth" labeled "probe-hidden-role" at time 2004
    And peer "stranger" submits 9000 putting "stranger" with roles "bogus" in "does-not-exist" labeled "probe-missing-role" at time 2004
    Then "probe-hidden-role" and "probe-missing-role" failed with identical restricted message
    When peer "stranger" submits 9022 leave request for "stealth" labeled "probe-hidden-leave" at time 2005
    And peer "stranger" submits 9022 leave request for "does-not-exist" labeled "probe-missing-leave" at time 2005
    Then "probe-hidden-leave" and "probe-missing-leave" failed with identical restricted message
    When peer "stranger" publishes kind 1 note "probe-hidden-kind" in "stealth" at time 2006
    And peer "stranger" publishes kind 1 note "probe-missing-kind" in "does-not-exist" at time 2006
    Then "probe-hidden-kind" and "probe-missing-kind" failed with identical restricted message
    When peer "alice" deletes group "stealth" via 9008 labeled "stealth-del" at time 2007
    Then peer "alice" receives OK true with empty message for "stealth-del"
    And peer "watcher" did not receive live event "stealth-del" on sub "watch-all"

  Scenario: hidden without private allows ordinary #h reads while restricting 39000-39005 and management kinds to members
    Given a running NIP-29 relay with NIP-42 auth
    When peer "alice" connects, authenticates, and creates group "openhide" via 9007 at time 2500
    And peer "alice" submits 9002 making "openhide" hidden without private at time 2501
    And peer "alice" publishes kind 9 note "openhide-note" in "openhide" at time 2502
    And peer "bob" connects and authenticates
    And peer "bob" queries #h "openhide" in sub "bob-h"
    Then peer "bob" receives event "openhide-note" on sub "bob-h"
    And peer "bob" receives 1 event on sub "bob-h"
    When peer "bob" queries 39000 metadata for "openhide" in sub "bob-meta"
    Then peer "bob" receives 0 events and EOSE on sub "bob-meta"
    When peer "alice" submits 9000 putting "bob" with roles "" in "openhide" at time 2503
    And peer "bob" queries 39000 metadata for "openhide" in sub "bob-meta2"
    Then peer "bob" receives 1 event on sub "bob-meta2"

  Scenario: 9009 invites are readable only by current authenticated admins (never ex-admin authors)
    Given a running NIP-29 relay with NIP-42 auth
    When peer "alice" connects, authenticates, and creates group "invclub" via 9007 at time 3000
    And peer "alice" submits 9000 putting "bob" with roles "admin" in "invclub" at time 3001
    And peer "alice" submits 9009 invite "alice-inv" with code "vip" in "invclub" at time 3002
    And peer "bob" connects and authenticates
    And peer "bob" queries kind 9009 for "invclub" in sub "bob-inv"
    Then peer "bob" receives event "alice-inv" on sub "bob-inv"
    When peer "carol" connects, authenticates, and submits 9021 join request for "invclub" at time 3003
    And peer "carol" queries kind 9009 for "invclub" in sub "carol-inv"
    Then peer "carol" receives 0 events and EOSE on sub "carol-inv"
    When peer "bob" submits 9000 putting "alice" with roles "" in "invclub" at time 3004
    And peer "alice" queries kind 9009 for "invclub" in sub "alice-ex-inv"
    Then peer "alice" receives 0 events and EOSE on sub "alice-ex-inv"

  Scenario: restricted, closed, 9002 validation, 9009 validation, and supported_kinds work distinctly
    Given a running NIP-29 relay without auth
    When peer "alice" connects and creates group "openroom" via 9007 at time 4000
    And peer "outsider" connects and publishes kind 9 note "open-msg" in "openroom" at time 4001
    Then peer "outsider" receives OK true with empty message for "open-msg"
    When peer "alice" submits 9002 making "openroom" restricted and closed with supported_kinds "9" at time 4002
    Then peer "alice" receives OK true with empty message for the last event
    When peer "outsider" publishes kind 9 note "denied-msg" in "openroom" at time 4003
    Then peer "outsider" receives OK false with prefix "restricted:" for "denied-msg"
    When peer "outsider" submits 9021 join request for "openroom" at time 4004
    Then peer "outsider" receives OK false with prefix "restricted:" for the last event
    When peer "alice" submits 9009 invite "bad-codes" with two distinct codes "a,b" in "openroom" at time 4005
    Then peer "alice" receives OK false with prefix "invalid:" for "bad-codes"
    When peer "alice" submits 9009 invite "bad-exp" with code "good" and invalid expiration "nope" in "openroom" at time 4005
    Then peer "alice" receives OK false with prefix "invalid:" for "bad-exp"
    When peer "alice" submits 9009 invite "exp-inv" with code "oldcode" and expiration 100 in "openroom" at time 4005
    Then peer "alice" receives OK false with prefix "invalid:" for "exp-inv"
    When peer "alice" submits 9009 invite "good-inv" with code "pass123" in "openroom" at time 4006
    Then peer "alice" receives OK true with empty message for "good-inv"
    When peer "outsider" submits 9021 join request with code "pass123" for "openroom" at time 4007
    Then peer "outsider" receives OK true with empty message for the last event
    When peer "outsider" publishes kind 1 note "wrong-kind" in "openroom" at time 4008
    Then peer "outsider" receives OK false with prefix "restricted:" for "wrong-kind"
    When peer "outsider" publishes kind 9 note "good-kind" in "openroom" at time 4009
    Then peer "outsider" receives OK true with empty message for "good-kind"
    When peer "alice" submits 9002 with contradictory private and public flags on "openroom" at time 4010
    Then peer "alice" receives OK false with prefix "invalid:" for the last event
    When peer "alice" submits 9002 with non-u16 supported_kinds "abc" on "openroom" at time 4011
    Then peer "alice" receives OK false with prefix "invalid:" for the last event
    When peer "alice" submits 9002 with empty supported_kinds on "openroom" at time 4012
    Then peer "alice" receives OK true with empty message for the last event
    When peer "outsider" publishes kind 9 note "blocked-empty-kinds" in "openroom" at time 4013
    Then peer "outsider" receives OK false with prefix "restricted:" for "blocked-empty-kinds"
    When peer "alice" submits 9002 with valueless scalar tags and extra tag on "openroom" at time 4014
    Then peer "alice" receives OK true with empty message for the last event

  Scenario: PreviousTagPolicy VerifyKnown and Require enforce valid prefixes including multi-h events
    Given a running NIP-29 relay with PreviousTagPolicy "VerifyKnown"
    When peer "alice" connects and creates group "prev-v" via 9007 labeled "v-create" at time 5000
    Then peer "alice" receives OK true with empty message for "v-create"
    When peer "alice" publishes kind 9 note "v-no-prev" in "prev-v" at time 5001
    Then peer "alice" receives OK true with empty message for "v-no-prev"
    When peer "alice" publishes kind 9 note "v-empty-prev" in "prev-v" with empty previous tag at time 5002
    Then peer "alice" receives OK false with prefix "invalid:" for "v-empty-prev"
    When peer "alice" publishes kind 9 note "v-unknown-prev" in "prev-v" with previous "deadbeef" at time 5003
    Then peer "alice" receives OK false with prefix "invalid:" for "v-unknown-prev"
    When peer "alice" publishes kind 9 note "v-good-prev" in "prev-v" with previous from "v-create" at time 5004
    Then peer "alice" receives OK true with empty message for "v-good-prev"

  Scenario: PreviousTagPolicy Require demands known prefixes after 9007 and across multi-h groups
    Given a running NIP-29 relay with PreviousTagPolicy "Require"
    When peer "alice" connects and creates group "req-a" via 9007 labeled "ra-create" at time 6000
    And peer "alice" creates group "req-b" via 9007 labeled "rb-create" at time 6000
    Then peer "alice" receives OK true with empty message for "rb-create"
    When peer "alice" publishes kind 9 note "ra-missing-prev" in "req-a" at time 6001
    Then peer "alice" receives OK false with prefix "invalid:" for "ra-missing-prev"
    When peer "alice" publishes kind 9 note "multi-partial" in "req-a,req-b" with previous from "ra-create" at time 6002
    Then peer "alice" receives OK false with prefix "invalid:" for "multi-partial"
    When peer "alice" publishes kind 9 note "multi-both" in "req-a,req-b" with previous from "ra-create,rb-create" at time 6003
    Then peer "alice" receives OK true with empty message for "multi-both"
