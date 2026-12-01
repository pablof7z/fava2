Feature: Reactive follow sets and filter composition
  fava.follows(authors) exposes a LiveQuery<PublicKey> over kind-3 contact lists with no relay
  settings of its own. Apps can start it directly or plug it into Filter::authors(...) so feeds
  react automatically to offline follows, unfollows, account switches, logout, and outside follows.

  # FR-005, FR-007: 11277/transcript^4 (2026-06-19), 17599/transcript^288 (2026-08-12), 8e21731b L96 (2026-11-03)
  @FR-005 @FR-007
  Scenario: Offline follow publication updates fava.follows immediately and ignores non-kind-3 events
    Given an offline fava runtime
    When alice logs in
    And alice publishes a kind 10000 event tagging carol
    And alice publishes a new follow list following "bob" with malformed tag '["p", "not-hex"]' at creation time 1000
    And we observe follows of "alice"
    Then the live follow set becomes "bob"

  # FR-005, FR-006: 48994/transcript^9, ^119 (2026-11-02), 8e21731b L11, L96 (2026-11-03)
  @FR-005 @FR-006
  Scenario: Filter::authors(fava.follows(current_pubkey)) reacts to follow, unfollow, and account switch
    Given an offline fava runtime
    And signed kind-1 notes are cached
      | author | content   | created_at |
      | bob    | from bob  | 100        |
      | carol  | from carol | 101       |
      | dave   | from dave | 102        |
    When alice logs in
    And we subscribe to kind-1 notes authored by the current account's follows
    And alice publishes a new follow list following "bob" at creation time 1000
    Then the subscribed note contents become "from bob"
    When alice edits her latest follow list to unfollow bob and follow carol at creation time 1001 and publishes it
    Then the subscribed note contents become "from carol"
    When dave logs in
    And dave publishes a new follow list following "bob" at creation time 1000
    Then the subscribed note contents become "from bob"

  # FR-006, FR-008: 11277/transcript^8, ^10 (2026-06-19), 01a084f9 (2026-09-10), 48994/transcript^254, ^511 (2026-11-02)
  @FR-006 @FR-008
  Scenario: Outside follow from another device updates a composed note subscription on the outer relay
    Given a fava runtime with mock relay "wss://relay.example/"
    And mock relay "wss://relay.example/" stores signed kind-1 notes
      | author | content    | created_at |
      | bob    | from bob   | 100        |
      | carol  | from carol | 101        |
    When alice logs in
    And we subscribe to kind-1 notes authored by the current account's follows on relay "wss://relay.example/"
    And alice publishes a new follow list following "bob" at creation time 1000
    Then the subscribed note contents become "from bob"
    When mock relay "wss://relay.example/" pushes a newer signed kind-3 follow list by alice following "bob, carol" at creation time 1005
    Then the subscribed note contents become "from bob, from carol"

  # FR-005, FR-006: 1165/transcript^394 (2026-09-07), 48994/transcript^119 (2026-11-02)
  @FR-005 @FR-006
  Scenario: Observing follows of multiple authors and clearing on logout
    Given an offline fava runtime
    When alice logs in
    And alice publishes a new follow list following "bob" at creation time 1000
    And carol logs in
    And carol publishes a new follow list following "dave" at creation time 1000
    And we observe follows of "alice, carol"
    Then the live follow set becomes "bob, dave"
    When alice logs in
    And we observe follows of the current account
    Then the live follow set becomes "bob"
    When the current account logs out
    Then the live follow set becomes ""
