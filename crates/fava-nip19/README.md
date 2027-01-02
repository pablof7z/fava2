# fava-nip19

Decode the NIP-19 strings users paste, scan or receive (`npub`, `nsec`, `note`, `nprofile`,
`nevent`, `naddr`, `nrelay`) into typed Rust values, and encode keys, event ids and references,
with relay hints, into shareable text. All seven encodings work in both directions.

## Decode incoming text

`decode(&str)` takes bare NIP-19 Bech32 text, such as `npub1…` or `nevent1…`, and returns a `Nip19`;
`encode(&Nip19)` returns lowercase text. Both return `Result<_, Error>`.

```rust
# use fava_nip19::{Nip19, decode, encode};
# use fava_primitives::EventId;
# let input = encode(&Nip19::Nevent {
#     id: EventId::from_byte_array([2; 32]),
#     relays: vec!["wss://relay.example".into()],
#     author: None,
#     kind: Some(1),
# })?;
match decode(&input)? {
    Nip19::Npub(public_key) | Nip19::Nprofile { public_key, .. } => {
        println!("profile {public_key}");
    }
    Nip19::Nevent { id, relays, kind, .. } => {
        println!("event {id} (kind {kind:?}), try {relays:?}");
    }
    other => println!("not handled here: {other:?}"),
}
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Locate references in a message

`nip27_references(&str)` returns the original spelling, half-open UTF-8 byte range, and typed
public key or event pointer for each reference in source order. The same API in Swift is
`nip27References(content:)`. It recognizes NIP-27 `nostr:` references and standalone public NIP-19
pointers. Malformed tokens remain ordinary text. The caller decides how Markdown and links display.

## Produce shareable text

```rust
# use fava_nip19::{Nip19, encode};
# use fava_primitives::PublicKey;
# let author = PublicKey::from_byte_array([1; 32]);
let link = encode(&Nip19::Naddr {
    identifier: "my-article".into(),
    public_key: author,
    kind: 30023,
    relays: vec!["wss://relay.example".into()],
})?;
assert!(link.starts_with("naddr1"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Share an event

`Nip19::encode_event(&Event, relays)` picks the reference for you: `naddr` for an addressable kind
(30000 to 39999), taking the coordinate from the event and its first `d` tag, and `nevent` for every
other kind, carrying the id, author and kind. There is no need to copy fields into a `Nip19`.

```rust
# use fava_nip19::Nip19;
# use fava_primitives::{Event, KIND_TEXT_NOTE, PublicKey, EventId, Timestamp, Tags};
# let event = Event {
#     id: EventId::from_byte_array([2; 32]),
#     pubkey: PublicKey::from_byte_array([1; 32]),
#     created_at: Timestamp::from_secs(1),
#     kind: KIND_TEXT_NOTE,
#     tags: Tags::new(),
#     content: String::new(),
#     sig: None,
# };
let link = Nip19::encode_event(&event, ["wss://relay.example"])?;
assert!(link.starts_with("nevent1"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

An addressable event with no `d` tag has the empty identifier, as NIP-01 reads it. Encoding fails
only when a relay hint or the identifier is longer than 255 bytes.

## Share a public key

`Nip19::encode_pubkey(&PublicKey, relays)` gives `npub` when `relays` is empty and `nprofile`
carrying the hints, in the order given, otherwise. It fails only when a relay hint is longer than
255 bytes.

```rust
# use fava_nip19::Nip19;
# use fava_primitives::PublicKey;
# let author = PublicKey::from_byte_array([1; 32]);
assert!(Nip19::encode_pubkey(&author, Vec::<String>::new())?.starts_with("npub1"));
assert!(Nip19::encode_pubkey(&author, ["wss://relay.example"])?.starts_with("nprofile1"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Values

Keys and event ids are `PublicKey` and `EventId`. A decoded `Nip19` holds
key bytes, not encoded strings.

| `Nip19` variant | Value |
| --- | --- |
| `Npub` | Public key |
| `Nsec` | Private key bytes (`[u8; 32]`), not checked for curve validity |
| `Note` | Event id |
| `Nprofile` | Public key and relay hints |
| `Nevent` | Event id, relay hints, optional author and kind |
| `Naddr` | Identifier, public key, kind and relay hints |
| `Nrelay` | Relay address (deprecated by NIP-19) |

Reference kinds are `u32`. Relay hints are plain strings and keep their spelling, order and
duplicates. An `naddr` identifier may be empty.

## Format rules

Decoding accepts lowercase or uppercase Bech32 and rejects a bad checksum, bad padding, a missing
required field, or a key, id or kind of the wrong size. Unknown TLV fields are ignored; the first
occurrence of a singular field is used. Text fields must be UTF-8. Each TLV value holds up to 255
bytes; encoding fails if a field is longer.

## Swift

With the `uniffi` feature (which turns on `fava-primitives`'s) the crate projects `Nip19`,
`encode`, `decode`, `encode_event` and `encode_pubkey` for Swift through `fava-uniffi`. In Swift
`Error` is `Nip19Error`. See [Swift bindings](../../docs/specs/swift-bindings.md).
