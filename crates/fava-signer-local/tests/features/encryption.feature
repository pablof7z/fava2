Feature: LocalSigner NIP-04 and NIP-44 encryption
  fava-signer-local exposes both NIP-04 and NIP-44 version 2 encryption capabilities via Option,
  supports peer-to-peer and self encryption/decryption, and interoperates with Signer::decrypt
  format auto-detection.

  # FR-005: 48997/transcript^9, ^192 (2026-11-02), Pi 01a07702 (2026-09-07)
  @FR-005
  Scenario: Local signer exposes both NIP-04 and NIP-44 encryption capabilities
    Given a generated local signer named alice
    Then alice exposes NIP-04 encryption support
    And alice exposes NIP-44 encryption support

  # FR-005: 48997/transcript^9, ^192 (2026-11-02), 17599/transcript^288 (2026-08-12)
  @FR-005
  Scenario: NIP-44 encrypts and decrypts between two signers and to oneself
    Given a generated local signer named alice
    And a generated local signer named bob
    When alice encrypts "hello nip44" for bob with NIP-44
    Then bob decrypts that ciphertext from alice with NIP-44 to "hello nip44"
    And alice decrypting that ciphertext as self with NIP-44 fails
    When alice encrypts "private note" for alice with NIP-44
    Then alice decrypts that ciphertext from alice with NIP-44 to "private note"

  # FR-005: 48997/transcript^9, ^192 (2026-11-02), 17599/transcript^288 (2026-08-12)
  @FR-005
  Scenario: NIP-04 encrypts and decrypts between two signers using the standard ?iv= format
    Given a generated local signer named alice
    And a generated local signer named bob
    When alice encrypts "hello nip04" for bob with NIP-04
    Then the ciphertext contains "?iv="
    And bob decrypts that ciphertext from alice with NIP-04 to "hello nip04"

  # FR-006: 49962/transcript^903, ^962 (2026-11-06), 17599/transcript^288 (2026-08-12)
  @FR-006
  Scenario: Signer decrypt auto-detects both NIP-04 and NIP-44 ciphertexts
    Given a generated local signer named alice
    And a generated local signer named bob
    When alice encrypts "legacy message" for bob with NIP-04
    Then bob auto-decrypts that ciphertext from alice to "legacy message"
    When alice encrypts "modern message" for bob with NIP-44
    Then bob auto-decrypts that ciphertext from alice to "modern message"
