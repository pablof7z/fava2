Feature: Mixing public and private list items
  Private items live in an event's encrypted content as a JSON array of tags. Private edits are
  synchronous data edits that never decrypt; finalizing fails until the draft is encrypted, while
  public-only edits leave existing ciphertext untouched and need no encryption.

  # FR-004, FR-006, FR-007: 17599/transcript^288 (2026-08-12), 9417d933 lines 608, 729, 981, 1007 (2026-11-05/06)
  @FR-004 @FR-006 @FR-007
  Scenario: Mixing public and private items requires encryption before finalizing
    Given an empty list of kind 10000
    When the list adds the public items
      | ["p", "{alice}"] |
    And the list adds the private items
      | ["p", "{bob}"] |
    And the list is finalized for alice
    Then finalizing fails as unencrypted
    When the list is encrypted for alice
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event's public tags are
      | ["p", "{alice}"] |
    And reading the decrypted finalized event returns the private items
      | ["p", "{bob}"] |

  # FR-006, FR-007, FR-008: 9417d933 lines 635, 729, 758 (2026-11-05/06)
  @FR-006 @FR-007 @FR-008
  Scenario: Chaining private additions and removals on a decrypted list
    Given an existing decrypted event of kind 10000 by alice with public tags
      | ["p", "{alice}"] |
    And that existing decrypted event has private items
      | ["p", "{bob}"]   |
      | ["p", "{carol}"] |
    When a list starts from that decrypted event
    And the list removes the private item '["p", "{bob}"]'
    And the list adds the private items
      | ["p", "{dave}"] |
    And the list is encrypted for alice
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event's public tags are
      | ["p", "{alice}"] |
    And reading the decrypted finalized event returns the private items
      | ["p", "{carol}"] |
      | ["p", "{dave}"]  |

  # FR-007: 9417d933 line 981 (2026-11-06)
  @FR-007
  Scenario: Adding another private item after encrypting requires encrypting again
    Given an empty list of kind 10000
    When the list adds the private items
      | ["p", "{alice}"] |
    And the list is encrypted for alice
    And the list adds the private items
      | ["p", "{bob}"] |
    And the list is finalized for alice
    Then finalizing fails as unencrypted
    When the list is encrypted for alice
    And the list is finalized for alice
    Then finalizing succeeds
    And reading the decrypted finalized event returns the private items
      | ["p", "{alice}"] |
      | ["p", "{bob}"]   |

  # FR-005: 9417d933 line 608 (2026-11-05)
  @FR-005
  Scenario: Public-only edits on a decrypted list keep its existing ciphertext without re-encrypting
    Given an existing decrypted event of kind 10000 by alice with ciphertext "sealed-nip04?iv=old" and public tags
      | ["p", "{alice}"] |
    And that existing decrypted event has private items
      | ["p", "{bob}"] |
    When a list starts from that decrypted event
    And the list adds the public items
      | ["p", "{carol}"] |
    And the list is finalized for alice
    Then finalizing succeeds
    And the finalized event has content "sealed-nip04?iv=old"
    And the finalized event's public tags are
      | ["p", "{alice}"] |
      | ["p", "{carol}"] |
