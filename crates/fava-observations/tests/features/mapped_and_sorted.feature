Feature: Live mapped value projection and Seen-based sorting
  mapped projects an observation's selected events into a live deduplicated value set that stays
  quiet when a replacement leaves the set unchanged, alongside Seen counts and timestamps per value
  and By::{Count, Newest, Oldest} ordering.

  # FR-009: 49094/transcript^10,^92 (2026-11-03)
  @FR-009
  Scenario: mapped tracks live deduplicated values across arrivals, replacements, and removals without spurious wakes
    Given a mapped hashtag observation "tags" on kind 10000
    When Alice publishes kind-10000 event "l1" at time 10 with hashtags "rust,nostr"
    And Bob publishes kind-10000 event "l2" at time 20 with hashtags "nostr,bitcoin"
    Then mapped observation "tags" values are "bitcoin,nostr,rust"
    When I record the values revision of mapped observation "tags"
    And Alice publishes kind-10000 event "l1-same" at time 30 with hashtags "rust,nostr"
    Then mapped observation "tags" values revision is unchanged
    And mapped observation "tags" values are "bitcoin,nostr,rust"
    When Alice publishes kind-10000 event "l1-new" at time 40 with hashtags "nostr,fava"
    Then mapped observation "tags" values are "bitcoin,fava,nostr"
    When Bob publishes a kind-5 deletion targeting "l2" at time 50
    Then mapped observation "tags" values are "fava,nostr"

  # FR-009: 49094/transcript^3808,^4066,^4128,^4327 (2026-11-04)
  @FR-009
  Scenario: mapped counts distinct supporting events and orders values by Count, Newest, and Oldest
    Given a mapped hashtag observation "tags" on kind 1
    When Alice publishes kind-1 event "m1" at time 10 with hashtags "nostr,nostr,rust"
    And Bob publishes kind-1 event "m2" at time 30 with hashtags "nostr"
    And Carol publishes kind-1 event "m3" at time 20 with hashtags "rust"
    And Dave publishes kind-1 event "m4" at time 25 with hashtags "nostr"
    Then mapped observation "tags" seen for "nostr" has 3 events with newest 30 and oldest 10
    And mapped observation "tags" seen for "rust" has 2 events with newest 20 and oldest 10
    And mapped observation "tags" ordered by Count is "nostr,rust"
    And mapped observation "tags" ordered by Newest is "nostr,rust"
    When Bob publishes a kind-5 deletion targeting "m2" at time 40
    Then mapped observation "tags" seen for "nostr" has 2 events with newest 25 and oldest 10
    When Alice publishes a kind-5 deletion targeting "m1" at time 50
    Then mapped observation "tags" seen for "nostr" has 1 event with newest 25 and oldest 25
    And mapped observation "tags" seen for "rust" has 1 event with newest 20 and oldest 20
    And mapped observation "tags" ordered by Oldest is "rust,nostr"
    And mapped observation "tags" ordered by Newest is "nostr,rust"
