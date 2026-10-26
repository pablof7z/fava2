# fava-nip19

Encode and decode every NIP-19 format: `npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`,
and the deprecated `nrelay`.

`decode` returns a typed `Nip19` value; `encode` turns that value into lowercase Bech32 text.
Keys and event ids use `fava-primitives` types. References retain relay hints in order, including
duplicates, and preserve their text. Kinds in references are full 32-bit unsigned values.

```rust
use fava_nip19::{Nip19, decode, encode};
use fava_primitives::PublicKey;

let public_key = PublicKey::from_hex(
    "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d",
)?;
let profile = Nip19::Nprofile {
    public_key,
    relays: vec!["wss://relay.example".into()],
};
let shared = encode(&profile)?;
assert_eq!(decode(&shared)?, profile);
# Ok::<(), Box<dyn std::error::Error>>(())
```

Decoding checks the original Bech32 checksum, padding and required payload fields. Unknown TLV
fields are ignored; the first occurrence of a singular field is used. Each TLV field can hold up
to 255 bytes. An `naddr` identifier may be empty. Text fields must be UTF-8. `Error` describes
malformed text, missing fields and fields that cannot be encoded.
