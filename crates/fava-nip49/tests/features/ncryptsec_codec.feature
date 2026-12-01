Feature: NIP-49 ncryptsec password encryption and decryption
  fava-nip49 encrypts 32-byte Nostr private keys with a password into ncryptsec Bech32 strings
  and decrypts ncryptsec strings back to the original 32-byte private key.

  # FR-001: 48731/transcript^6, ^19 (2026-10-27)
  @FR-001
  Scenario: Decrypting the official NIP-49 test vector
    Given the official NIP-49 ncryptsec test vector
    When the ncryptsec is decrypted with password "nostr"
    Then decryption succeeds
    And the decrypted private key matches hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"

  # FR-002: 48731/transcript^6, ^19 (2026-10-27)
  @FR-002
  Scenario: Encrypting a private key with a password and decrypting it back
    Given private key hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"
    When the private key is encrypted with password "mypassword"
    Then encryption succeeds
    And the encrypted text starts with "ncryptsec1"
    When the encrypted text is decrypted with password "mypassword"
    Then decryption succeeds
    And the decrypted private key matches hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"

  # FR-001, FR-002: 48731/transcript^6, ^19 (2026-10-27)
  @FR-001 @FR-002
  Scenario: NFKC-equivalent Unicode passwords decrypt the same ncryptsec
    Given private key hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"
    When the private key is encrypted with the unnormalized NIP-49 password
    Then encryption succeeds
    When the encrypted text is decrypted with the NFKC-normalized NIP-49 password
    Then decryption succeeds
    And the decrypted private key matches hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"

  # FR-002: 48731/transcript^6, ^19 (2026-10-27)
  @FR-002
  Scenario: Decrypting an ncryptsec with the wrong password fails
    Given private key hex "3501454135014541350145413501453fefb02227e449e57cf4d3a3ce05378683"
    When the private key is encrypted with password "mypassword"
    And the encrypted text is decrypted with password "wrongpassword"
    Then decryption fails
