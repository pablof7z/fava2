Feature: Relay request lifecycle, EOSE, CLOSED, covering, and folding
  A request tracks Pending, Active, and Closed states beside its EOSE flag, routes inbound events
  directly to fava-events ahead of EOSE, covers partial overlaps against open subscriptions without
  mutating sent REQs, delivers immediate EOSE to late joiners, keeps narrower pending filters
  separate from later unconstrained filters, and folds backfilled single-holder REQs on EOSE.

  # FR-006, FR-007, FR-008: 794/transcript^2969 (2026-09-10), 164/transcript^3555 (2026-09-14), 48767/transcript^2222 (2026-10-30)
  @FR-006 @FR-007 @FR-008
  Scenario: A request moves from Pending to Active to EOSE, forwards events before EOSE, and stays open after EOSE
    Given a fresh stepped relay with a held event sink for "wss://relay1.example"
    When Alice opens a request for kinds [1] and authors [alice] on the relay
    Then Alice's request progress is Pending with eose false
    When the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    Then Alice's request progress becomes Active with eose false
    When the relay replies with an EVENT by alice saying "stored-note" on the latest REQ
    And the relay replies with EOSE on the latest REQ
    Then the event sink has received "stored-note" from "wss://relay1.example"
    And Alice's request progress is Active with eose false
    When the event sink settles
    Then Alice's request progress is Active with eose true
    When the relay replies with an EVENT by alice saying "live-note" on the latest REQ
    Then the event sink has received "live-note" from "wss://relay1.example"
    And Alice's request progress is Active with eose true

  # FR-009: 794/transcript^2969 (2026-09-10), 48909 (2026-11-02)
  @FR-009
  Scenario: CLOSED reports the relay's reason and resets on reconnect
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice opens a request for kinds [1] and authors [alice] on the relay with callbacks
    And Bob opens a request for kinds [0] and authors [bob] on the relay
    And the next connection attempt succeeds
    And the relay writes 2 pending REQs after debounce
    When the relay replies with CLOSED "rate-limited: slow down" on Alice's subscription
    Then Alice's request progress becomes Closed with "rate-limited: slow down" and eose false
    And Alice's on_closed callback has received "rate-limited: slow down"
    When the relay drops the active connection
    Then Alice's request progress becomes Pending with eose false
    When 100 milliseconds elapse
    And the next connection attempt succeeds
    And the relay writes 2 queued REQs immediately
    Then Alice's request progress becomes Active with eose false

  # FR-010: 164/transcript^1664 (2026-09-14)
  @FR-010
  Scenario: Partial overlap against an open subscription sends only the uncovered authors
    Given relay1 is connected
    And the request debounce is 5 milliseconds
    When Alice opens a request for kinds [1] and authors [alice, bob] on relay1
    And the debounce window completes on relay1
    Then relay1 has received 1 scenario REQ with authors [alice, bob]
    When Carol opens a request for kinds [1] and authors [bob, carol] on relay1
    And the debounce window completes on relay1
    Then relay1 has received 2 scenario REQs with authors [alice, bob] then [carol]
    And the open subscription for [alice, bob] has 2 holders

  # FR-011: 164/transcript^1490 (2026-09-14), 49094/transcript^3383 (2026-11-04)
  @FR-011
  Scenario: A request arriving after a subscription was sent does not merge into or replace it
    Given relay1 is connected
    And the request debounce is 5 milliseconds
    When Alice requests kinds [1] and authors [alice] from relay1
    And 1 millisecond later Bob requests kinds [1] and authors [bob] from relay1
    And 5 milliseconds have elapsed since Alice's request
    Then relay1 receives exactly one REQ for these requests
    And its filter is kinds [1] and authors [alice, bob]
    When Carol opens a request for kinds [1] and authors [carol] on relay1
    And the debounce window completes on relay1
    Then relay1 has received 2 scenario REQs with authors [alice, bob] then [carol]

  # FR-012: 48909/transcript^892 (2026-11-02)
  @FR-012
  Scenario: A late joiner to an EOSEd subscription receives EOSE immediately without a new REQ
    Given relay1 is connected
    And the request debounce is 5 milliseconds
    When Alice opens a request for kinds [1] and authors [alice] on relay1
    And the debounce window completes on relay1
    And Bob joins with kinds [1] and authors [alice] on relay1 with an on_eose callback
    Then Bob's request progress is Active with eose true
    And Bob's on_eose callback has fired 1 time
    And relay1 still has only 1 scenario REQ

  # FR-013: 2026-12-01 user ruling (forward order)
  @FR-013
  Scenario: A narrower pending request is not merged into a broader unconstrained request arriving after it
    Given relay1 is connected
    And the request debounce is 5 milliseconds
    When Alice requests kinds [1] and authors [alice] from relay1
    And 1 millisecond later Bob requests unconstrained kinds [1] from relay1
    And 5 milliseconds have elapsed since Alice's request
    Then relay1 receives exactly two REQs for these requests

  # FR-014: 49094/transcript^3165 (2026-11-04)
  @FR-014
  Scenario: A growing single-holder request folds backfilled subscriptions into one new REQ on EOSE
    Given a fresh stepped relay for "wss://relay1.example"
    When Alice opens a request for kinds [1] and tag e [a, b, c] on the relay
    And the next connection attempt succeeds
    And the relay writes the pending REQ after debounce
    And the relay replies with EOSE on the latest REQ
    When Alice updates her request to kinds [1] and tag e [a, b, c, d]
    And the relay writes the pending REQ after debounce
    Then the latest REQ asks for tag e [d] without a limit
    When the relay replies with EOSE on the latest REQ
    And the relay writes the fold REQ immediately
    Then the fold REQ uses a new ID and asks for tag e [a, b, c, d] with limit 1
    And neither previous subscription has received CLOSE yet
    When the relay replies with EOSE on the fold REQ
    And the relay writes 2 queued CLOSE messages immediately
    Then both previous subscriptions have received CLOSE and the fold subscription stays open with 1 holder
