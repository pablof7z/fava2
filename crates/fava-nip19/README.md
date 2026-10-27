# fava-nip19

Encode and decode NIP-19 strings for displaying, sharing and accepting Nostr keys, event ids and
references. `fava-nip19` maps Bech32 prefixes and payloads to typed `Nip19` values.

## Encode and decode

`encode(&Nip19)` produces lowercase text. `decode(&str)` returns a `Nip19` value. Both return
`Result<_, Error>`.

```rust
# use fava_nip19::{Nip19, decode, encode};
# use fava_primitives::PublicKey;
# let public_key = PublicKey::from_byte_array([1; 32]);
let profile = Nip19::Nprofile {
    public_key,
    relays: vec!["wss://relay.example".into()],
};
let shared = encode(&profile)?;

if let Nip19::Nprofile { public_key: author, relays } = decode(&shared)? {
    assert_eq!(author, public_key);
    assert_eq!(relays, vec!["wss://relay.example"]);
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Supported values

Every NIP-19 encoding is supported in both directions. Keys and event ids use `PublicKey` and
`EventId` from `fava-primitives`. Public and private key text is hex; `npub` and `nsec` name their
Bech32 encodings. Decoded values contain key bytes rather than encoded strings.

| `Nip19` variant | Value |
| --- | --- |
| `Npub` | Decoded public key (`npub` is its Bech32 encoding) |
| `Nsec` | Decoded private key bytes (`[u8; 32]`; `nsec` is their Bech32 encoding) |
| `Note` | Event id |
| `Nprofile` | Public key and relay hints |
| `Nevent` | Event id, relay hints, optional author and kind |
| `Naddr` | Identifier, public key, kind and relay hints |
| `Nrelay` | Relay address (deprecated by NIP-19) |

Reference kinds are `u32`. Relay hints retain their spelling, order and duplicates. An `naddr`
identifier may be empty.

## Format rules

Decoding accepts lowercase or uppercase Bech32 and checks its checksum, padding and required
payload fields. Unknown TLV fields are ignored; the first occurrence of a singular field is used.
Text fields must be UTF-8. Each TLV value can hold up to 255 bytes; encoding fails if a field
exceeds that size.
