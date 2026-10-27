# fava-nip19

NIP-19 encoding and decoding of human-facing Nostr keys, ids and shareable references.

## Requested

> this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs

2026-10-26, current Codex conversation; exact session and UTC time unavailable. The user corrected
the placement and incomplete `npub`/`nsec` support after asking about `nevent`, `nprofile` and
`naddr`.

> public key is ALWAYS hex
> secret key is ALWAYS hex (and should be called "private key", not "secret")
>
> nsec => bech32 private key
> npub => bech32 public key

2026-10-27, current Codex conversation; exact session and UTC message time unavailable.

> use digdig read 01a1780b-0cf6-7f11-89b2-565b3818b4dd/transcript to see what I requested for the e2e repl
>
> I want the same for nip19 support using fava-nip19 crate with commands like /encode $event1 [note1|nevent1|naddr1] or /encode $bob [npub|nprofile] or /decode naddr1.... /decode nevent1.... etc etc

2026-10-27, current Codex conversation; exact session and UTC message time unavailable. Adjacent
([End-to-end apps](e2e-apps.md)): the proposed NIP-19 REPL delegates its codecs to `fava-nip19`.

## Assumptions

- A1. **Owner.** `fava-nip19` owns every NIP-19 codec. It depends only on `fava-primitives` for
  shared values and `bech32` for the encoding algorithm. `fava-primitives` has no NIP-19 API or
  dependency; applications call `fava-nip19` at their display and input edges, and
  `fava-event-builder` calls it to write content mentions ([event-builder](event-builder.md) A15).
- A2. **API.** `encode(&Nip19) -> Result<String, Error>` and `decode(&str) -> Result<Nip19, Error>`
  are the codec operations. `Nip19` represents `npub`, `nsec`, `note`, `nprofile`, `nevent`,
  `naddr` and deprecated `nrelay`. Keys and ids use `PublicKey` and `EventId`; private keys are
  32 bytes, without curve validation. Reference kinds are `u32`, preserving NIP-19's four-byte
  field independently of the narrower `Kind` used for events.
- A3. **Metadata.** Relay hints are strings, preserving spelling, order and duplicates without
  URL normalization. Text fields use UTF-8. Unknown or inapplicable TLVs are ignored. The first
  occurrence of a singular field is used. An empty `naddr` identifier is valid. `nrelay` uses
  its type-0 field for the relay address.
- A4. **Format.** Use original Bech32, never Bech32m. Reject invalid checksum or padding,
  malformed TLV lengths, missing required fields and incorrectly sized keys, ids or kinds.
  Each TLV value is at most 255 bytes. Reuse the dependency's checksum constants with its
  1023-character code-length restriction removed; NIP-19 recommends an application limit of
  5000 characters rather than requiring a codec limit.
- A5. **Key representation.** Public and private key text is hex. `npub` and `nsec` name their
  Bech32 encodings. `Nip19` contains the decoded bytes; decoding does not leave encoded strings
  in key fields.
- A6. **Proposed consumer.** The NIP-19 REPL design is specified in
  [End-to-end apps](e2e-apps.md) A42–A47. It uses the existing codec API; no event projection,
  shared object state or command language is added to `fava-nip19`.

## Design

`decode` returns one `Nip19` enum. `Npub(PublicKey)`, `Nsec([u8; 32])` and `Note(EventId)`
represent bare values. `Nprofile` carries a public key and relay hints. `Nevent` carries an event
id, relay hints and optional author and kind. `Naddr` carries an identifier, public key, kind and
relay hints. `Nrelay(String)` represents a relay address.

`encode` writes lowercase text, with the required type-0 TLV first, relay hints in their supplied
order, then author and kind where present. `decode` accepts either Bech32 letter case. All
references return structured values and hints; fetching and routing remain with their existing
owners.
