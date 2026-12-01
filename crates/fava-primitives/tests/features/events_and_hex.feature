Feature: Owned Nostr events, hex keys, canonical IDs, and verification
  fava-primitives owns Nostr's Event, EventId, PublicKey, and Signature values without an external
  nostr crate. Events carry an optional signature until signed externally, compute canonical NIP-01
  SHA-256 ids, verify ids and BIP-340 signatures, and represent keys and ids strictly as hex.

  # FR-001, FR-002: 48301/transcript^107, ^201 (2026-10-25), 48553/transcript^124 (2026-10-26)
  @FR-001 @FR-002
  Scenario: Computing a canonical NIP-01 event id and keeping sig absent until signed
    Given an unsigned event of kind 1 by alice at creation time 1700000000 with content "hello nostr" and tag '["t", "nostr"]'
    When its canonical NIP-01 id is computed
    Then the computed id matches the SHA-256 of its NIP-01 serialization
    And the event has no signature
    And verifying the event fails as unsigned

  # FR-002: 6f0b5ae4 (2026-09-03), 48301/transcript^107 (2026-10-25)
  @FR-002
  Scenario: Verifying a signed relay event and detecting tampered fields or invalid signatures
    Given a signed event parsed from the real relay corpus
    Then verifying the event succeeds
    When the event content is tampered to "altered"
    Then verifying the event fails with an id mismatch
    When the event content is restored and its signature is corrupted
    Then verifying the event fails with an invalid signature

  # FR-003: 11308/transcript^38 (2026-07-28), docs/specs/primitives.md L42 (2026-10-26), 48739/transcript^214 (2026-10-27)
  @FR-003
  Scenario: Public keys accept hex only and reject Bech32 encodings
    Given a 64-character hex public key in uppercase
    When it is parsed as a public key
    Then public key parsing succeeds and renders as lowercase hex
    When the string "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg" is parsed as a public key
    Then public key parsing fails
