Feature: Incremental replacement, deletion, expiration, and signature updates
  fava-observations delivers minimal per-step changes: exact-ID filters retain their explicitly
  requested version through replacement while non-exact views replace in one combined change or
  remove when predicates no longer match; deletions and NIP-40 expirations remove held events from
  all views including exact-ID ones; and same-ID signature upgrades update existing holders.

  # FR-002, FR-003: Codex 01a14395-48ee-7860-adb6-e985684bd03c (2026-10-16, docs/EXPLICIT_REQUIREMENTS.md:1615), 48262/transcript^3547 (2026-10-22), 48858/transcript^110 (2026-10-28)
  @FR-002 @FR-003
  Scenario: Replacement updates matching views in one combined change and preserves an exact-ID version
    Given Alice prepares addressable kind-30000 event "v1" at time 10 with hashtag "rust"
    And Alice prepares addressable kind-30000 event "v2" at time 20 with hashtag "not-rust"
    And Alice prepares addressable kind-30000 event "v3" at time 30 with no hashtag
    And I open observation "exact-id" for exact ID of "v1"
    And I open observation "rust" for hashtag "rust"
    And I open observation "not-rust" for hashtag "not-rust"
    And I open observation "kind-30000" for kind 30000
    When prepared event "v1" arrives
    Then observation "exact-id" holds "v1"
    And observation "rust" holds "v1"
    And observation "kind-30000" holds "v1"
    And observation "not-rust" has received 0 changes
    When prepared event "v2" arrives
    Then observation "exact-id" has received 1 change
    And observation "exact-id" holds "v1"
    And observation "rust"'s last change added nothing and removed only "v1"
    And observation "rust" holds nothing
    And observation "not-rust"'s last change added only "v2" and removed nothing
    And observation "not-rust" holds "v2"
    And observation "kind-30000"'s last change added only "v2" and removed only "v1"
    And observation "kind-30000" holds "v2"
    When prepared event "v3" arrives
    Then observation "exact-id" has received 1 change
    And observation "exact-id" holds "v1"
    And observation "not-rust"'s last change added nothing and removed only "v2"
    And observation "not-rust" holds nothing
    And observation "kind-30000"'s last change added only "v3" and removed only "v2"
    And observation "kind-30000" holds "v3"

  # FR-002, FR-004: 48262/transcript^3547 (2026-10-22), 48267/transcript^1760 (2026-10-24)
  @FR-002 @FR-004
  Scenario: A resolved deletion removes a held event from broad and exact-ID observations
    Given Alice's kind-1 note "n1" exists at time 10
    And I open observation "broad" for kind 1
    And I open observation "exact" for exact ID of "n1"
    Then observation "broad" holds "n1"
    And observation "exact" holds "n1"
    When Alice publishes a kind-5 deletion targeting "n1" at time 20
    Then observation "broad"'s last change added nothing and removed only "n1"
    And observation "broad" holds nothing
    And observation "exact"'s last change added nothing and removed only "n1"
    And observation "exact" holds nothing

  # FR-002, FR-004: 48277/transcript^306,^370 (2026-10-17), 48858/transcript^512 (2026-10-28)
  @FR-002 @FR-004
  Scenario: An expiring event is automatically removed from broad and exact-ID observations when its deadline passes
    Given Alice's kind-1 note "exp1" with an imminent NIP-40 expiration arrives
    And I open observation "broad" for kind 1
    And I open observation "exact" for exact ID of "exp1"
    Then observation "broad" holds "exp1"
    And observation "exact" holds "exp1"
    When "exp1"'s expiration deadline passes without further input
    Then observation "broad"'s last change added nothing and removed only "exp1"
    And observation "broad" holds nothing
    And observation "exact"'s last change added nothing and removed only "exp1"
    And observation "exact" holds nothing

  # FR-002, FR-005: 48262/transcript^3547 (2026-10-22)
  @FR-002 @FR-005
  Scenario: A same-ID signature upgrade reaches holding observations as an update
    Given an unsigned copy of Alice's kind-1 note "u1" is stored at time 10 from relay "wss://one.example"
    And I open observation "notes" for kind 1
    Then observation "notes" holds "u1" without a signature
    When the signed copy of "u1" arrives from relay "wss://one.example"
    Then observation "notes" has received 2 changes
    And observation "notes"'s last change added only "u1" and removed nothing
    And observation "notes" holds "u1" with a signature
