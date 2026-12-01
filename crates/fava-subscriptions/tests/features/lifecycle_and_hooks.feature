Feature: Per-relay progress, conversation hooks, teardown, close_on_eose, and grouping
  Each relay reports raw progress and conversation hooks without aggregate wrappers.
  Callers can release demand via explicit close(), drop teardown, or per-relay close_on_eose,
  and opt out of shared wire REQs with groupable(false).

  # FR-005: 1165/transcript^297 (2026-09-07), 794/transcript^2969 (2026-09-10), 48909/transcript^1114, ^1140 (2026-11-02)
  @FR-005
  Scenario: Per-relay progress and conversation hooks report events, EOSE, and CLOSED per relay
    Given relay "r1" holds a kind 1 note by alice saying "hello nostr"
    And relay "r2" refuses all requests
    When a listening subscription opens on exclusive relays "r1,r2" for kind 1
    Then relay "r1" eventually reports event seen then EOSE
    And relay "r1" progress reads EOSE
    And relay "r2" eventually reports CLOSED with "rate-limited: slow down"
    And relay "r2" progress reads CLOSED with "rate-limited: slow down"

  # FR-006: 48804/transcript^164, ^179 (2026-10-28)
  @FR-006
  Scenario: Explicit close() releases relay REQs while handles remain held and is idempotent
    Given a subscription on exclusive relays "r1" for kind 1 with a retained requests handle
    Then relay "r1" has received 1 wire REQ
    When close() is called on the subscription
    Then every wire REQ on relay "r1" is eventually closed
    And the retained requests handle is empty and closed
    When the live filters change to kind 0
    And close() is called on the subscription again
    Then relay "r1" still has 1 wire REQ total

  # FR-006: 48804/transcript^164 (2026-10-28)
  @FR-006
  Scenario: Dropping the last holder of a subscription releases its relay REQs
    Given a subscription on exclusive relays "r1" for kind 1
    Then relay "r1" has received 1 wire REQ
    When the subscription is dropped
    Then every wire REQ on relay "r1" is eventually closed

  # FR-007: 50734/transcript^11, ^201, ^627 (2026-11-06)
  @FR-007
  Scenario: close_on_eose releases each relay at its own EOSE without closing a shared live REQ
    Given silent relays
    And a live subscription on exclusive relays "r1" for kind 1
    When a listening close_on_eose subscription opens on exclusive relays "r1,r2,r3" for kind 1
    Then relay "r1" has received 1 wire REQ
    And relay "r2" has received 1 wire REQ
    And relay "r3" has received 1 wire REQ
    When relay "r1" answers its held requests with EOSE
    Then the active requests eventually ask relays "r2,r3"
    And the hooks have heard EOSE for "r1"
    And relay "r1" wire REQ is still open
    When relay "r3" answers its held requests with EOSE
    Then the active requests eventually ask relays "r2"
    And every wire REQ on relay "r3" is eventually closed
    And relay "r2" wire REQ is still open

  # FR-008: 48909/transcript^1357 (2026-11-02)
  @FR-008
  Scenario: groupable(false) opens an unshared wire REQ instead of joining an existing one
    Given silent relays
    And a live subscription on exclusive relays "r1" for kind 1
    Then relay "r1" has received 1 wire REQ
    When a second groupable subscription opens on exclusive relays "r1" for kind 1
    Then relay "r1" still has 1 wire REQ total
    When a non-groupable subscription opens on exclusive relays "r1" for kind 1
    Then relay "r1" eventually has 2 wire REQs total
