Feature: Checking shell capability compatibility without Blossom coupling
  A host shell checks a decoded manifest's required (R) capabilities against what the shell
  provides, never blocks on absent optional (O) capabilities, and preserves unregistered custom
  capabilities without a hardcoded allowlist while handing off artifact hashes and Blossom server
  hints cleanly to a separate Blossom client.

  # FR-004: 49306/transcript^22, ^118 (2026-11-30)
  @FR-004
  Scenario: A shell providing all required capabilities supports a manifest even when optional capabilities are absent
    Given a kind 35129 manifest event by alice with description "Calendar" and tags
      | d | calendar                                                         |
      | x | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | R | relay                                                            |
      | R | storage                                                          |
      | O | theme                                                            |
    When the event is decoded as a napplet manifest
    And compatibility is checked against shell capabilities "relay, storage"
    Then the manifest is reported as supported
    And no required capabilities are missing
    And the exposed capabilities are "relay, storage"

  # FR-004: 49306/transcript^22, ^118 (2026-11-30)
  @FR-004
  Scenario: A shell missing a required capability reports it as missing and unsupported
    Given a kind 35129 manifest event by alice with description "Calendar" and tags
      | d | calendar                                                         |
      | x | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | R | relay                                                            |
      | R | storage                                                          |
    When the event is decoded as a napplet manifest
    And compatibility is checked against shell capabilities "relay"
    Then the manifest is reported as unsupported
    And the missing required capabilities are "storage"

  # FR-004: 49306/transcript^22, ^118 (2026-11-30)
  @FR-004
  Scenario: A manifest with no required capabilities is supported by a shell with zero capabilities
    Given a kind 35129 manifest event by alice with description "Static calculator" and tags
      | d | calculator                                                       |
      | x | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
    When the event is decoded as a napplet manifest
    And compatibility is checked against shell capabilities ""
    Then the manifest is reported as supported
    And no required capabilities are missing

  # FR-004, FR-005: 49306/transcript^22, ^31, ^118 (2026-11-30)
  @FR-004 @FR-005
  Scenario: An unregistered required capability is preserved without an allowlist and enforced during compatibility checks
    Given a kind 35129 manifest event by alice with description "Calendar sync" and tags
      | d      | cal-sync                                                         |
      | x      | 186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99 |
      | R      | calendar-sync                                                    |
      | server | https://blobs.example.org                                        |
    When the event is decoded as a napplet manifest
    And compatibility is checked against shell capabilities "relay"
    Then the manifest is reported as unsupported
    And the missing required capabilities are "calendar-sync"
    When compatibility is checked against shell capabilities "relay, calendar-sync"
    Then the manifest is reported as supported
    And the decoded manifest has artifact hash "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99"
    And the decoded manifest has Blossom server hints "https://blobs.example.org"
