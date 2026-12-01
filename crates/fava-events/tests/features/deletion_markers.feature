Feature: Resolved NIP-09 deletion markers and coordinate cutoffs
  fava-events stores kind 5 deletion events even when they name another author's event, emits
  resolved deletes and author-qualified mark_deleted markers in one EventChange, and enforces
  same-author coordinate cutoffs.

  # FR-008, FR-009: 48272/transcript^138 (2026-10-19), 48271/transcript^3494 (2026-10-21), 50905/transcript^493 (2026-11-25)
  @FR-008 @FR-009
  Scenario: A local deletion is stored, emits author-qualified markers, and removes only its author's event from queries
    Given fava-events is running
    And Alice's local note "alice-note" without relays has been processed
    And Bob's local note "bob-note" without relays has been processed
    When Alice's local kind 5 deletion "alice-del" at timestamp 20 naming "alice-note" and "bob-note" arrives
    And fava-events finishes processing
    Then "alice-del" is queryable by id
    And the change for "alice-del" deletes only "alice-note" and marks Alice-qualified IDs for "alice-note" and "bob-note"
    And a broad query for kind 1 returns only "bob-note"

  # FR-009: 6f7b4939 side-convo L70 & L79 (2026-10-23), 50905/transcript^493 (2026-11-25)
  @FR-009
  Scenario: A coordinate deletion removes the current version, suppresses older or equal arrivals, and admits newer versions
    Given fava-events is running
    And Alice's kind 0 event "profile-10" at timestamp 10 has been processed
    When Alice's kind 5 coordinate deletion "coord-del" at timestamp 20 for Alice's kind 0 arrives
    And fava-events finishes processing
    Then the change for "coord-del" deletes "profile-10" and marks a coordinate cutoff for Alice's kind 0 at timestamp 20
    When Alice's kind 0 event "profile-15" at timestamp 15 arrives
    And fava-events finishes processing
    Then no new change was emitted
    When Alice's kind 0 event "profile-25" at timestamp 25 arrives
    And fava-events finishes processing
    Then "profile-25" was emitted and is queryable by id

  # FR-009: 6f7b4939 side-convo L70 & L79 (2026-10-23)
  @FR-009
  Scenario: A coordinate deletion older than the current version leaves the current version intact
    Given fava-events is running
    And Alice's kind 0 event "profile-30" at timestamp 30 has been processed
    When Alice's kind 5 coordinate deletion "old-coord-del" at timestamp 20 for Alice's kind 0 arrives
    And fava-events finishes processing
    Then the change for "old-coord-del" deletes nothing
    And a broad query for kind 0 returns only "profile-30"
