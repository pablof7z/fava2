Feature: Shared immutable live values and wake-only change signals
  fava-live exposes one uniform Live<T> view for changing and fixed values, reads immutable
  snapshots synchronously without consuming wakes, and delivers wake-only change signals with
  no polling.

  # FR-001, FR-002: 893/transcript^568 (2026-09-04), 1165/transcript^209 (2026-09-06)
  @FR-001 @FR-002
  Scenario: Reading synchronous immutable snapshots from a shared live value
    Given a live text value "account" initialized with "alice"
    And a live view "reader" attached to "account"
    When "reader" retains its current snapshot as "before"
    And the live text value "account" is updated to "bob"
    Then the retained snapshot "before" still reads "alice"
    And the live text value "account" snapshot reads "bob"
    And the view "reader" snapshot reads "bob"

  # FR-001, FR-002: 893/transcript^568 (2026-09-04), 1165/transcript^209 (2026-09-06)
  @FR-001 @FR-002
  Scenario: Plain fixed values work anywhere a live view is expected
    Given a fixed live text view "relay" with value "wss://relay.example"
    Then the view "relay" snapshot reads "wss://relay.example"
    And the view "relay" reports closed
    And awaiting a change on view "relay" reports closed

  # FR-002, FR-003: 1284/transcript^1909 (2026-09-03), 794/transcript^3611 (2026-09-10)
  @FR-002 @FR-003
  Scenario: Change signals wake readers to reread the latest value and coalesce multiple updates
    Given a live text value "account" initialized with "alice"
    And a live view "reader" attached to "account"
    And a change cursor "cursor" armed on view "reader"
    When the live text value "account" is updated to "bob"
    And the live text value "account" is updated to "carol"
    And the live text value "account" is updated to "dave"
    Then awaiting a change on cursor "cursor" wakes once
    And the view "reader" snapshot reads "dave"
    And cursor "cursor" has no pending wake

  # FR-003: 794/transcript^3611 (2026-09-10)
  @FR-003
  Scenario: Multiple views receive independent change signals and clones start caught up
    Given a live text value "account" initialized with "alice"
    And a live view "first" attached to "account"
    And a live view "second" attached to "account"
    When the live text value "account" is updated to "bob"
    And awaiting a change on view "first" wakes once
    And a live view "clone" is cloned from view "first"
    Then awaiting a change on view "second" wakes once
    And the view "second" snapshot reads "bob"
    And view "clone" has no pending wake
    When the live text value "account" is updated to "carol"
    Then awaiting a change on view "first" wakes once
    And awaiting a change on view "clone" wakes once
    And the view "clone" snapshot reads "carol"
