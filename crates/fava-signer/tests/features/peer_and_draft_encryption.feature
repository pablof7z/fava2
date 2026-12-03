Feature: Peer extraction and NIP-44 draft encryption
  fava_signer::peer identifies the other party of an encrypted event, and EventBuilder::encrypt(&signer)
  always encrypts pending content with NIP-44 so legacy NIP-04 payloads upgrade to NIP-44 on save.

  # FR-006: 49962/transcript^870,962 (2026-11-06)
  @FR-006
  Scenario: Peer extraction uses the author when someone else wrote the event
    Given an existing event of kind 4 by bob with p tag for alice
    When the encryption peer is extracted for reader alice
    Then the extracted peer is bob

  # FR-006: 49962/transcript^870,962 (2026-11-06)
  @FR-006
  Scenario: Peer extraction uses the first p tag for a sent direct message, or self when none exists
    Given an existing event of kind 4 by alice with p tag for bob
    When the encryption peer is extracted for reader alice
    Then the extracted peer is bob
    Given an existing event of kind 4 by alice with no tags
    When the encryption peer is extracted for reader alice
    Then the extracted peer is alice

  # FR-006: 17599/transcript^288 (2026-08-12), 49962/transcript^962 (2026-11-06)
  @FR-006
  Scenario: Peer extraction uses the reader itself for own replaceable and addressable lists
    Given an existing event of kind 10000 by alice with p tag for bob
    When the encryption peer is extracted for reader alice
    Then the extracted peer is alice
    Given an existing event of kind 30000 by alice with d tag "mutes" and p tag for bob
    When the encryption peer is extracted for reader alice
    Then the extracted peer is alice

  # FR-007: 49962/transcript^931,962 (2026-11-06)
  @FR-007
  Scenario: EventBuilder::encrypt always writes NIP-44 to the target peer or self and sets the author
    Given a signer for alice with both NIP-04 and NIP-44 encryption
    When alice encrypts a draft of kind 4 with pending content "hello bob" for peer bob
    Then draft encryption succeeds
    And the last crypto operation was NIP-44 encrypt for peer bob
    And finalizing that encrypted draft produces author alice and content "nip44:bob:hello bob"
    When alice encrypts a draft of kind 10000 with pending self-encrypted content "private-list"
    Then draft encryption succeeds
    And the last crypto operation was NIP-44 encrypt for peer alice
    And finalizing that encrypted draft produces author alice and content "nip44:alice:private-list"

  # FR-004, FR-007: 17539/transcript^22858 (2026-08-13), 49962/transcript^962 (2026-11-06)
  @FR-004 @FR-007
  Scenario: EventBuilder::encrypt fails immediately with NoEncryption when the signer lacks NIP-44
    Given a signer for alice with only NIP-04 encryption
    When alice encrypts a draft of kind 10000 with pending self-encrypted content "secret"
    Then draft encryption fails with no encryption

  # FR-005, FR-006, FR-007: 17599/transcript^288 (2026-08-12), 49962/transcript^931,962 (2026-11-06)
  @FR-005 @FR-006 @FR-007
  Scenario: Decrypting a legacy NIP-04 list event and re-encrypting its draft upgrades it to NIP-44
    Given a signer for alice with both NIP-04 and NIP-44 encryption
    And an existing event of kind 10000 by alice with content "old-secret?iv=iv123" and p tag for bob
    When alice extracts the peer, decrypts that event, and re-encrypts a kind 10000 draft to self
    Then draft encryption succeeds
    And the crypto operation log was
      | NIP-04 decrypt for peer alice |
      | NIP-44 encrypt for peer alice |
    And finalizing that encrypted draft produces author alice and content "nip44:alice:old-secret"
