Feature: Shareable reference helpers for events and public keys
  Nip19::encode_event chooses naddr1 for addressable 3xxxx kinds and nevent1 for every other kind;
  Nip19::encode_pubkey chooses npub1 without relay hints and nprofile1 with relay hints in order.

  # FR-003: 48789/transcript^1430 (2026-10-28)
  @FR-003
  Scenario: Addressable 3xxxx event encodes as naddr1 with its coordinate and relay hints
    Given an event of kind 30023 by alice with d tag "intro"
    When the event is encoded with Nip19::encode_event and relays
      | wss://a.example |
      | wss://b.example |
    Then encoding succeeds with prefix "naddr1"
    When that encoded text is decoded
    Then decoding succeeds as naddr for identifier "intro", author alice, kind 30023, and relays
      | wss://a.example |
      | wss://b.example |

  # FR-003: 48789/transcript^1430 (2026-10-28)
  @FR-003
  Scenario: Regular non-3xxxx event encodes as nevent1 with its id, author, kind, and relay hints
    Given an event of kind 1 by alice
    When the event is encoded with Nip19::encode_event and relays
      | wss://a.example |
    Then encoding succeeds with prefix "nevent1"
    When that encoded text is decoded
    Then decoding succeeds as nevent for that event with relays
      | wss://a.example |

  # FR-003: 48789/transcript^1430 (2026-10-28)
  @FR-003
  Scenario: Replaceable non-3xxxx event encodes as nevent1 rather than naddr1
    Given an event of kind 10002 by alice
    When the event is encoded with Nip19::encode_event and relays
      | wss://a.example |
    Then encoding succeeds with prefix "nevent1"
    When that encoded text is decoded
    Then decoding succeeds as nevent for that event with relays
      | wss://a.example |

  # FR-004: 48789/transcript^1534,^1543 (2026-10-28), 8616/transcript^4 (2026-06-09)
  @FR-004
  Scenario: Public key with no relay hints encodes as npub1
    Given alice's public key
    When the public key is encoded with Nip19::encode_pubkey and no relays
    Then encoding succeeds with prefix "npub1"
    When that encoded text is decoded
    Then decoding succeeds as npub for alice

  # FR-004: 48789/transcript^1534,^1543 (2026-10-28), 8616/transcript^4 (2026-06-09)
  @FR-004
  Scenario: Public key with relay hints encodes as nprofile1 in order
    Given alice's public key
    When the public key is encoded with Nip19::encode_pubkey and relays
      | wss://b.example |
      | wss://a.example |
    Then encoding succeeds with prefix "nprofile1"
    When that encoded text is decoded
    Then decoding succeeds as nprofile for alice with relays
      | wss://b.example |
      | wss://a.example |
