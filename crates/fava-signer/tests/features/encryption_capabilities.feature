Feature: Encryption capability discovery and NIP-04 / NIP-44 auto-detect decryption
  Signers advertise optional NIP-04 and NIP-44 support via Option<&dyn Encryption> with no
  separate boolean capability flags, and Signer::decrypt routes ?iv= ciphertexts to NIP-04 and
  other ciphertexts to NIP-44 while refusing immediately when the needed part is absent.

  # FR-004: 1165/transcript^302 (2026-09-07), 48997/transcript^192 (2026-11-02)
  @FR-004
  Scenario: A signer without encryption parts reports neither NIP-04 nor NIP-44
    Given a signer for alice with no encryption
    Then the signer reports no NIP-04 capability
    And the signer reports no NIP-44 capability

  # FR-004: 48997/transcript^192 (2026-11-02)
  @FR-004
  Scenario: A signer with only NIP-44 reports NIP-44 through Arc<dyn Signer> and no NIP-04
    Given a signer for alice with only NIP-44 encryption
    Then the signer reports no NIP-04 capability
    And the signer reports NIP-44 capability

  # FR-005: 17599/transcript^288 (2026-08-12), 49962/transcript^903,962 (2026-11-06)
  @FR-005
  Scenario: Decrypting auto-detects NIP-04 by ?iv= and routes all other ciphertext to NIP-44
    Given a signer for alice with both NIP-04 and NIP-44 encryption
    When alice decrypts ciphertext "legacy-payload?iv=abc123" from bob
    Then decryption succeeds with plaintext "legacy-payload"
    And the last crypto operation was NIP-04 decrypt for peer bob
    When alice decrypts ciphertext "v2-base64-payload" from bob
    Then decryption succeeds with plaintext "v2-base64-payload"
    And the last crypto operation was NIP-44 decrypt for peer bob

  # FR-004, FR-005: 17539/transcript^22858 (2026-08-13), 48997/transcript^192 (2026-11-02)
  @FR-004 @FR-005
  Scenario: Decrypting fails immediately with NoEncryption when the signer lacks the detected scheme
    Given a signer for alice with only NIP-44 encryption
    When alice decrypts ciphertext "legacy-payload?iv=abc123" from bob
    Then decryption fails with no encryption
    Given a signer for alice with only NIP-04 encryption
    When alice decrypts ciphertext "v2-base64-payload" from bob
    Then decryption fails with no encryption

  # FR-005: 48997/transcript^9 (2026-11-02)
  @FR-005
  Scenario: A decryption refusal from the encryption part surfaces as a signer error
    Given a signer for alice whose encryption refuses with "bad ciphertext"
    When alice decrypts ciphertext "v2-base64-payload" from bob
    Then decryption fails with signer error "bad ciphertext"
