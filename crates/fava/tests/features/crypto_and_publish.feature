Feature: Delegated signing, decrypt-once EncryptionStore, and single-door publish
  Fava delegates sign, encrypt, and decrypt to the logged-in session, caches decrypted
  and encrypted payloads per account in an optional EncryptionStore, and forwards
  publish(draft) to fava-publications without knowing protocol types or encryption.

  Scenario: sign uses the logged-in signer and fails with NoSigner when logged out or read-only
    Given a fresh Fava instance
    When signing a note draft is attempted
    Then signing fails with NoSigner
    When alice logs in read-only
    And signing a note draft is attempted
    Then signing fails with NoSigner
    When alice logs in with a signer
    And signing a note draft is attempted
    Then signing succeeds with author alice

  Scenario: decrypt caches plaintext in EncryptionStore per account for decrypt-once reads
    Given a fresh Fava instance with an encryption store
    And an encrypted kind 4 message "secret plan" from alice to bob
    When bob decrypts an empty-content event while logged out
    Then decryption succeeds with plaintext ""
    When bob logs in with a signer
    And bob decrypts the encrypted message
    Then decryption succeeds with plaintext "secret plan" and leaves the event untouched
    And the signer decrypted 1 time
    When bob logs in read-only
    And bob decrypts the encrypted message
    Then decryption succeeds with plaintext "secret plan" and leaves the event untouched
    And the signer decrypted 1 time
    When carol logs in read-only
    And carol attempts to decrypt the encrypted message
    Then decryption fails with NoSigner

  Scenario: publish rejects an unencrypted draft as Unencrypted and delivers once encrypted
    Given a fresh Fava instance
    And alice logs in with a signer
    When alice publishes an unencrypted draft with pending encrypted content to relay "r1"
    Then publishing fails with unencrypted build error
    When alice encrypts that draft with Fava and publishes it to relay "r1"
    Then publishing succeeds and relay "r1" accepts the event
    And Fava's publication state reports relay "r1" accepted
