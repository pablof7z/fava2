Feature: NIP-19 encoding and decoding for all seven formats
  fava-nip19 encodes and decodes every NIP-19 format (npub, nsec, note, nprofile, nevent, naddr,
  nrelay) at the human-facing boundary, returning typed hex/raw values internally and rejecting
  non-Bech32 or invalid inputs.

  # FR-001, FR-002: docs/EXPLICIT_REQUIREMENTS.md L368 (2026-10-26), 48739/transcript^114,^214 (2026-10-27), 48791/transcript^342 (2026-10-28), 11308/transcript^38 (2026-07-28)
  @FR-001 @FR-002
  Scenario: Bare key and event-id formats encode and decode to typed internal values
    Given public key "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e"
    And private key "67dea2ed018072d675f5415ecfaed7d2597555e202d85b3d65ea4e58d2d92ffa"
    And event id "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a"
    When the public key is encoded as npub
    Then encoding succeeds with "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"
    When that encoded text is decoded
    Then decoding succeeds as npub with hex public key "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e"
    When the private key is encoded as nsec
    Then encoding succeeds with "nsec1vl029mgpspedva04g90vltkh6fvh240zqtv9k0t9af8935ke9laqsnlfe5"
    When that encoded text is decoded
    Then decoding succeeds as nsec with hex private key "67dea2ed018072d675f5415ecfaed7d2597555e202d85b3d65ea4e58d2d92ffa"
    When the event id is encoded as note
    Then encoding succeeds with prefix "note1"
    When that encoded text is decoded
    Then decoding succeeds as note with hex event id "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a"

  # FR-001: docs/EXPLICIT_REQUIREMENTS.md L368 (2026-10-26), docs/EXPLICIT_REQUIREMENTS.md L3819 (2026-10-27)
  @FR-001
  Scenario: Structured TLV formats encode and decode with all their fields
    When an nprofile is encoded for public key "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d" with relays
      | wss://r.x.com         |
      | wss://djbas.sadkb.com |
    Then encoding succeeds with "nprofile1qqsrhuxx8l9ex335q7he0f09aej04zpazpl0ne2cgukyawd24mayt8gpp4mhxue69uhhytnc9e3k7mgpz4mhxue69uhkg6nzv9ejuumpv34kytnrdaksjlyr9p"
    When that encoded text is decoded
    Then decoding succeeds as nprofile for public key "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d" with relays
      | wss://r.x.com         |
      | wss://djbas.sadkb.com |
    When an nevent is encoded for event id "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a", author "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e", kind 1, and relays
      | wss://relay.example |
    Then encoding succeeds with prefix "nevent1"
    When that encoded text is decoded
    Then decoding succeeds as nevent for event id "2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a2a", author "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e", kind 1, and relays
      | wss://relay.example |
    When an naddr is encoded for identifier "my-article", public key "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e", kind 30023, and relays
      | wss://relay.example |
    Then encoding succeeds with prefix "naddr1"
    When that encoded text is decoded
    Then decoding succeeds as naddr for identifier "my-article", public key "7e7e9c42a91bfef19fa929e5fda1b72e0ebc1a4c1141673e2794234d86addf4e", kind 30023, and relays
      | wss://relay.example |
    When an nrelay is encoded for "wss://relay.example"
    Then encoding succeeds with prefix "nrelay1"
    When that encoded text is decoded
    Then decoding succeeds as nrelay "wss://relay.example"

  # FR-005: 48739/transcript^114 (2026-10-27)
  @FR-005
  Scenario: Decoding rejects raw hex, corrupted checksums, and unknown prefixes
    When the text "2262e20836504c014ca723bc3d597621d53c832a18e03055ba9c596e54f1aea5" is decoded
    Then decoding fails
    When the text "npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjpt0" is decoded
    Then decoding fails
    When the text "unknown1qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqs5natv" is decoded
    Then decoding fails
