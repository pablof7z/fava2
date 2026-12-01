Feature: LocalSigner key lifecycle and derivation
  fava-signer-local generates random secp256k1 keys in memory, exports raw 32-byte private keys,
  constructs signers from raw private-key bytes or decoded NIP-19 nsec values, and derives x-only
  BIP-340 public keys while rejecting invalid keys and non-nsec NIP-19 entities.

  # FR-001, FR-002: 48731/transcript^6 (2026-10-27), 48739/transcript^214 (2026-10-27), 17541/transcript^10416 (2026-08-12)
  @FR-001 @FR-002
  Scenario: Generating a random local signer produces exportable private key bytes and a stable public key
    Given a generated local signer
    When its private key bytes are exported and imported into a new local signer
    Then constructing the signer succeeds
    And the imported signer derives the same public key as the generated signer
    And the imported signer exports the same private key bytes

  # FR-001, FR-002: 48791/transcript^342 (2026-10-28), 48739/transcript^214 (2026-10-27), BIP-340 vector 0
  @FR-001 @FR-002
  Scenario: Constructing a local signer from raw private key bytes derives the BIP-340 public key
    Given private key hex "0000000000000000000000000000000000000000000000000000000000000003"
    When a local signer is constructed from those private key bytes
    Then constructing the signer succeeds
    And the imported signer's public key hex is "f9308a019258c31049344f85f89d5229b531c845836f99b08601f113bce036f9"
    And the imported signer exports private key hex "0000000000000000000000000000000000000000000000000000000000000003"

  # FR-001: 48791/transcript^342, ^1525 (2026-10-28)
  @FR-001
  Scenario: Constructing a local signer from a decoded NIP-19 nsec succeeds and other entities fail
    Given a generated local signer
    When its private key is encoded as a NIP-19 nsec and decoded back
    And a local signer is constructed from that decoded NIP-19 value
    Then constructing the signer succeeds
    And the imported signer derives the same public key as the generated signer
    When its public key is encoded as a NIP-19 npub and decoded back
    And a local signer is constructed from that decoded NIP-19 value
    Then constructing the signer fails

  # FR-001: 48791/transcript^342 (2026-10-28)
  @FR-001
  Scenario: Invalid private key bytes are rejected
    Given private key hex "0000000000000000000000000000000000000000000000000000000000000000"
    When a local signer is constructed from those private key bytes
    Then constructing the signer fails
