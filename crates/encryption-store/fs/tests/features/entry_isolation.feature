Feature: Isolation between readers, peers, and ciphertexts
  Entries in fava-encryption-store-fs are keyed by (reader, peer, ciphertext) so another account
  on the same device, a different peer, or a different ciphertext never reads the wrong plaintext.

  # FR-003: 9417d933 lines 919, 930, 1014, 1030, 1036 (2026-11-06)
  @FR-003
  Scenario: Different readers on the same device are isolated for the same peer and ciphertext
    Given a fresh filesystem encryption store at an uncreated directory
    When alice records plaintext "alice secret" for peer bob and ciphertext "nip44:shared-cipher"
    And carol looks up ciphertext "nip44:shared-cipher" for peer bob
    Then the lookup misses
    When carol records plaintext "carol secret" for peer bob and ciphertext "nip44:shared-cipher"
    And alice looks up ciphertext "nip44:shared-cipher" for peer bob
    Then the lookup returns "alice secret"
    When carol looks up ciphertext "nip44:shared-cipher" for peer bob
    Then the lookup returns "carol secret"

  # FR-003: 9417d933 lines 919, 930, 1014, 1030 (2026-11-06)
  @FR-003
  Scenario: Different peers and different ciphertexts do not collide for the same reader
    Given a fresh filesystem encryption store at an uncreated directory
    When alice records plaintext "from bob" for peer bob and ciphertext "nip44:msg-1"
    And alice looks up ciphertext "nip44:msg-1" for peer carol
    Then the lookup misses
    When alice looks up ciphertext "nip44:msg-2" for peer bob
    Then the lookup misses
    When alice records plaintext "from carol" for peer carol and ciphertext "nip44:msg-1"
    And alice records plaintext "second from bob" for peer bob and ciphertext "nip44:msg-2"
    And alice looks up ciphertext "nip44:msg-1" for peer bob
    Then the lookup returns "from bob"
    When alice looks up ciphertext "nip44:msg-1" for peer carol
    Then the lookup returns "from carol"
    When alice looks up ciphertext "nip44:msg-2" for peer bob
    Then the lookup returns "second from bob"

  # FR-001, FR-003: 9417d933 lines 1014, 1030, 1036 (2026-11-06)
  @FR-001 @FR-003
  Scenario: Self-encrypted payloads are cached for the reader and isolated from other accounts
    Given a fresh filesystem encryption store at an uncreated directory
    When alice records plaintext '[["p","bob"]]' for peer alice and ciphertext "nip44:mute-list"
    And alice looks up ciphertext "nip44:mute-list" for peer alice
    Then the lookup returns '[["p","bob"]]'
    When bob looks up ciphertext "nip44:mute-list" for peer alice
    Then the lookup misses
    When bob looks up ciphertext "nip44:mute-list" for peer bob
    Then the lookup misses
