Feature: Backfill from fava-events and live growth beyond limits
  Opening an observation backfills stored matching events from fava-events as one change bounded by
  the cache's filter limits, while later matching arrivals join incrementally beyond that limit.
  One-shot queries return plain events ordered newest first within the filter limit.

  # FR-001, FR-002: 48277/transcript^370 (2026-10-17), 48262/transcript^2654 (2026-10-21), 48858/transcript^346,^452,^488 (2026-10-28)
  @FR-001 @FR-002
  Scenario: Backfill respects the filter limit as one change and live arrivals grow past it
    Given 25 stored kind-1 notes exist in fava-events
    When I open observation "notes" for kind 1 with limit 20
    Then observation "notes" has received 1 change
    And observation "notes"'s last change added 20 events and removed 0 events
    And observation "notes" holds 20 events
    When a new kind-1 note "live-26" arrives at time 100
    Then observation "notes" has received 2 changes
    And observation "notes"'s last change added only "live-26" and removed nothing
    And observation "notes" holds 21 events including "live-26"

  # FR-001, FR-002: 48464/transcript^98 (2026-10-22), 48858/transcript^452,^488 (2026-10-28)
  @FR-001 @FR-002
  Scenario: One-shot query returns plain events newest first within the filter limit
    Given Alice's kind-1 note "n10" exists at time 10
    And Alice's kind-1 note "n20" exists at time 20
    And Alice's kind-1 note "n30" exists at time 30
    And Alice's kind-1 note "n40" exists at time 40
    And Alice's kind-1 note "n50" exists at time 50
    When I run a one-shot query for kind 1 with limit 3
    Then the one-shot query returns events in order "n50,n40,n30"
