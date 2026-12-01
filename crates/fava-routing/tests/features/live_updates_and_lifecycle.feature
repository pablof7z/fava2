Feature: Live route updates, grow-only accumulation, teardown, and router lookup
  fava-routing serves in-memory picks immediately before slower routers finish, streams later
  discoveries additively without dropping earlier relays, tears down router work on final drop,
  and exposes installed routers by type.

  # FR-003, FR-004, FR-005: 1153/transcript^616 (2026-09-03), 1165/transcript^459 (2026-09-07), 5/transcript^2532, ^2895 (2026-10-06)
  @FR-003 @FR-004 @FR-005
  Scenario: Known destinations are usable immediately and stream updates until all routers finish
    Given a routing engine configured with routers
      | kind    | name      | relay             | authors |
      | include | app       | wss://app.example |         |
      | dynamic | discovery |                   |         |
    When a read route opens for authors "alice, bob"
    Then the route is not finished
    And the route selects relays
      | relay             |
      | wss://app.example |
    When dynamic router "discovery" updates while still unfinished with picks
      | relay               | authors |
      | wss://alice.example | alice   |
    And the route receives a live update
    Then the route is not finished
    And the route selects relays
      | relay               |
      | wss://alice.example |
      | wss://app.example   |
    When dynamic router "discovery" finishes with picks
      | relay               | authors |
      | wss://alice.example | alice   |
      | wss://bob.example   | bob     |
    And the route receives a live update
    Then the route is finished
    And the route selects relays
      | relay               |
      | wss://alice.example |
      | wss://app.example   |
      | wss://bob.example   |

  # FR-002, FR-004: 986/transcript^1151 (2026-09-09), 794/transcript^995 (2026-09-10)
  @FR-002 @FR-004
  Scenario: Routes only grow and retain earlier fallback relays after later discovery covers everyone
    Given a routing engine configured with routers
      | kind       | name      | relay                  | authors |
      | dynamic    | discovery |                        |         |
      | cover-rest | fallback  | wss://fallback.example |         |
    When a read route opens for authors "alice, bob"
    Then the route is not finished
    And the route selects relays
      | relay                  |
      | wss://fallback.example |
    When dynamic router "discovery" finishes with picks
      | relay               | authors |
      | wss://alice.example | alice   |
      | wss://bob.example   | bob     |
    And the route receives a live update
    Then the route is finished
    And the route selects relays
      | relay                  |
      | wss://alice.example    |
      | wss://bob.example      |
      | wss://fallback.example |

  # FR-005: 1165/transcript^459 (2026-09-07), 5/transcript^2895 (2026-10-06)
  @FR-005
  Scenario: Finishing with no new relays still advances the revision and wakes live observers
    Given a routing engine configured with routers
      | kind    | name      | relay | authors |
      | dynamic | discovery |       |         |
    When a read route opens for authors "alice"
    And the current route revision is recorded
    Then the route is not finished
    And the route selects no relays
    When dynamic router "discovery" finishes with no picks
    And the route receives a live update
    Then the route is finished
    And the route revision has increased
    And the route selects no relays

  # FR-005: 5/transcript^2895 (2026-10-06)
  @FR-005
  Scenario: An installed empty router list finishes immediately with no relays
    Given a routing engine installed with no routers
    When a read route opens for authors "alice"
    Then the route is finished
    And the route selects no relays

  # FR-006: 986/transcript^1151 (2026-09-09)
  @FR-006
  Scenario: Dropping the last retaining handle tears down only that route's router work
    Given a routing engine configured with routers
      | kind     | name    | relay | authors |
      | tracking | tracker |       |         |
    When two read routes open for author "alice"
    And a weak reference and live view are taken from the first route
    And the first route handle is dropped
    Then the tracker router has dropped 0 works
    When the first route's live view is dropped
    Then the first route's weak reference cannot be upgraded
    And the tracker router has dropped 1 work
    When the second route handle is dropped
    Then the tracker router has dropped 2 works

  # FR-007, FR-003: 48994/transcript^1093, ^1197 (2026-11-03)
  @FR-007 @FR-003
  Scenario: Typed router lookup returns a shared handle to the first installed matching router
    Given a routing engine installed with two shared routers and an include router
    When a read route opens for authors "alice"
    Then looking up the shared router type returns the first installed instance
    And looking up an uninstalled router type returns none
    When relay "wss://runtime.example" is added through the looked-up router handle
    And the route receives a live update
    Then the route selects relays
      | relay                 |
      | wss://app.example     |
      | wss://runtime.example |
