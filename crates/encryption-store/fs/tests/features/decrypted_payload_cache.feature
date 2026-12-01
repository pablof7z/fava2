Feature: Decrypt-once plaintext cache on disk
  fava-encryption-store-fs stores each decrypted payload as a <hash>.raw file in an app-provided
  directory so payloads are decrypted once and read back across lookups and restarts.

  # FR-001, FR-002: 49962/transcript^718, ^879, ^962 (2026-11-06)
  @FR-001 @FR-002
  Scenario: Cache miss returns nothing without creating the store directory
    Given a fresh filesystem encryption store at an uncreated directory
    When alice looks up ciphertext "nip44:unseen-payload" for peer bob
    Then the lookup misses
    And the store directory does not exist

  # FR-001, FR-002: 49962/transcript^718, ^879, ^962 (2026-11-06)
  @FR-001 @FR-002
  Scenario: Recording a decrypted payload writes a raw file and serves subsequent lookups
    Given a fresh filesystem encryption store at an uncreated directory
    When alice records plaintext "hey pablo, lunch tomorrow?" for peer bob and ciphertext "q0F3base64?iv=Zm9v"
    And alice looks up ciphertext "q0F3base64?iv=Zm9v" for peer bob
    Then the lookup returns "hey pablo, lunch tomorrow?"
    And the store directory holds 1 raw file matching the entry for alice, bob, and "q0F3base64?iv=Zm9v" with contents "hey pablo, lunch tomorrow?"

  # FR-001, FR-004: 49962/transcript^718, ^962 (2026-11-06)
  @FR-001 @FR-004
  Scenario: Recorded plaintexts persist when the store directory is reopened
    Given a fresh filesystem encryption store at an uncreated directory
    When alice records plaintext for peer bob and ciphertext "nip44:dm-001"
      """
      hola mundo
      second line with UTF-8: café
      """
    And the filesystem encryption store is reopened at the same directory
    And alice looks up ciphertext "nip44:dm-001" for peer bob
    Then the lookup returns
      """
      hola mundo
      second line with UTF-8: café
      """
