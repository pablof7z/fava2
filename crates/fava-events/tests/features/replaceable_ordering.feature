Feature: Replaceable and addressable best-version ordering
  fava-events selects the newest created_at version for replaceable and addressable coordinates,
  emits replaces for replaced current versions and superseded for late older arrivals, returns
  only the current version to broad queries, and keeps older versions queryable by exact ID.

  # FR-007: 01a14395 L309 (2026-10-16), 6f7b4939 side-convo L66 & L70 (2026-10-23), 50739/transcript^805 (2026-11-09)
  @FR-007
  Scenario: A newer replaceable event replaces the current version while exact-ID queries keep the older version
    Given fava-events is running
    And Alice's kind 0 event "profile-v1" at timestamp 10 has been processed
    When Alice's kind 0 event "profile-v2" at timestamp 20 arrives
    And fava-events finishes processing
    Then "profile-v2" was emitted replacing "profile-v1" and not superseded
    And a broad query for kind 0 returns only "profile-v2"
    And querying "profile-v1" by id returns "profile-v1"

  # FR-007: 01a14395 L309 (2026-10-16), 6f7b4939 side-convo L66 & L70 (2026-10-23)
  @FR-007
  Scenario: An older addressable event arriving late is marked superseded and remains queryable by ID
    Given fava-events is running
    And Alice's addressable kind 30000 event "list-new" with d tag "reading" at timestamp 20 has been processed
    When Alice's addressable kind 30000 event "list-old" with d tag "reading" at timestamp 10 arrives
    And fava-events finishes processing
    Then "list-old" was emitted as superseded without replacing anything
    And a broad query for kind 30000 returns only "list-new"
    And querying "list-old" by id returns "list-old"

  # FR-007: 48262/transcript^18 (2026-10-20), 50739/transcript^805 (2026-11-09)
  @FR-007
  Scenario: Addressable events with distinct d tags coexist without replacing each other
    Given fava-events is running
    When Alice's addressable kind 30000 event "list-one" with d tag "one" at timestamp 10 arrives
    And Alice's addressable kind 30000 event "list-two" with d tag "two" at timestamp 20 arrives
    And fava-events finishes processing
    Then neither "list-one" nor "list-two" replaced the other
    And a broad query for kind 30000 returns both "list-one" and "list-two"
