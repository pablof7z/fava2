Feature: Pending content encryption
  EventBuilder holds content marked for encryption and refuses finalize until EventBuilder::encrypt runs.
  Setting new pending encrypted content after encrypting blocks finalize again until encrypted,
  while plain drafts finalize directly without calling the encryptor.

  # FR-006: 9417d933 L981, L1007, L1014 (2026-11-06)
  @FR-006
  Scenario: Self-encrypted content blocks finalize until encrypted
    Given an empty draft
    When the draft's kind is set to 30078
    And the draft's content is set to self-encrypted "secret"
    And the draft is finalized for alice
    Then finalizing fails as unencrypted
    When the draft is encrypted with alice's encryptor
    And the draft is finalized for alice
    Then finalizing succeeds
    And the encryptor was called 1 time with peer self
    And the finalized event has kind 30078, author alice, and content "sealed(self):secret"

  # FR-006: 9417d933 L981, L1014 (2026-11-06)
  @FR-006
  Scenario: Peer-encrypted content passes the peer to the encryptor and unblocks finalize
    Given an empty draft
    When the draft's kind is set to 4
    And the draft's content is set to encrypted for bob "hi"
    And the draft is finalized for alice
    Then finalizing fails as unencrypted
    When the draft is encrypted with alice's encryptor
    And the draft is finalized for alice
    Then finalizing succeeds
    And the encryptor was called 1 time with peer bob
    And the finalized event has kind 4, author alice, and content "sealed(bob):hi"

  # FR-006: 9417d933 L981 (2026-11-06)
  @FR-006
  Scenario: Setting new pending encrypted content after encrypting requires encrypting again
    Given an empty draft
    When the draft's kind is set to 30078
    And the draft's content is set to self-encrypted "first"
    And the draft is encrypted with alice's encryptor
    And the draft's content is set to self-encrypted "second"
    And the draft is finalized for alice
    Then finalizing fails as unencrypted
    When the draft is encrypted with alice's encryptor
    And the draft is finalized for alice
    Then finalizing succeeds
    And the finalized event has kind 30078, author alice, and content "sealed(self):second"

  # FR-006: 9417d933 L981, L1007 (2026-11-06)
  @FR-006
  Scenario: Plain content needs no encryption and encrypt leaves it untouched
    Given an empty draft
    When the draft's kind is set to 1
    And the draft's content is set to "plain"
    And the draft is encrypted with alice's encryptor
    And the draft is finalized for bob
    Then finalizing succeeds
    And the encryptor was not called
    And the finalized event has kind 1, author bob, and content "plain"
