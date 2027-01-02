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

> yes: Nip19::encode_event(&event, relays) -- Nip19::encode_event determines whether to use nevent1 or naddr1 (3xxxx kind), hence the name instead of Nip19::nevent()

2026-10-28, Claude Code session `db811207-3f40-4f03-ae87-698c2e5b1d16`; exact time unavailable.
The answer to an agent who showed that encoding an event meant copying its fields into
`Nip19::Nevent { id, relays, author, kind }` by hand.

> yes, add encode_pubkey

2026-10-28, same session; exact time unavailable. Answers an agent's proposal of
`Nip19::encode_pubkey(&bob, relays)`, `npub1…` when `relays` is empty and `nprofile1…` otherwise,
mirroring `Nip19::encode_event`. The user had first floated "maybe encode_event and encode_pubkey ?
or $event.encode() and $bob.encode() ?" and declined the method form.

> Fix the missing APIs in fava2 itself, then finish the 29er Next port. Remove NMP entirely so the two libraries don’t need to coexist, and verify the app on iPhone and Mac. Use poteto mode and goal

2027-01-02, Codex session `01a2d6e2-6e67-7f12-a7ef-d962941d5351`. 29er Next needs typed references in message content.

## Assumptions

- A1. **Owner.** `fava-nip19` owns every NIP-19 codec. It depends only on `fava-primitives` for
  shared values and `bech32` for the encoding algorithm. `fava-primitives` has no NIP-19 API or
  dependency; applications call `fava-nip19` at their display and input edges, and
  `fava-event-builder` calls it to write content mentions ([event-builder](event-builder.md) A15).
- A2. **API.** `encode(&Nip19) -> Result<String, Error>` and `decode(&str) -> Result<Nip19, Error>`
  are the codec operations. `Nip19` represents `npub`, `nsec`, `note`, `nprofile`, `nevent`,
  `naddr` and deprecated `nrelay`. Keys and ids use `PublicKey` and `EventId`; private keys are
  32 bytes, without curve validation. Reference kinds are `u32`, preserving NIP-19's four-byte
  field independently of the narrower `u16` kind used for events.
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
- A6. **Consumer.** The NIP-19 REPL is specified in [End-to-end apps](e2e-apps.md) A42–A47
  and A93. It calls this API; no shared object state or command language is added to
  `fava-nip19`.
- A7. **Encoding an event.** `Nip19::encode_event<R: Into<String>>(&Event, impl IntoIterator<Item
  = R>) -> Result<String, Error>`, the user's spelling and name (Requested). Kinds 30000 to 39999
  (`is_addressable(kind)`) give `naddr` from `Event::coordinate()`; every other kind gives `nevent`
  with the id, `Some(author)` and `Some(kind)`. A replaceable kind (0, 3, 10000 to 19999) is an
  `nevent`, as the user's "3xxxx" draws the line; NIP-19's own wording would also allow `naddr`
  with an empty identifier there. The result is text, not a `Nip19`, because the function's job is
  the shareable string (the user's ruling shows `Nip19::encode_event` as the encoding, not as a
  constructor). A missing `d` tag is the empty identifier, as `Event::coordinate()` and NIP-01
  read it, so the function cannot fail for that; it fails only on a relay hint or identifier over
  255 bytes (A4). Relay hints are not normalized (A3). A reader who needs the structured form
  decodes the text.
- A8. **Encoding a public key.** `Nip19::encode_pubkey<R: Into<String>>(&PublicKey, impl
  IntoIterator<Item = R>) -> Result<String, Error>`, the user's name (Requested), shaped like
  `encode_event`. An empty relay list gives `npub`; any hint gives `nprofile` with the hints in the
  order given (A3). The choice is the function's, as `encode_event` chooses by kind, so a caller
  never writes an `Nprofile` with no hints. It fails only on a relay hint over 255 bytes (A4). The
  result is text, as in A7.

- A9. **Content references (2027-01-02).** Read NIP-27 `nostr:` references and standalone
  public NIP-19 pointers with the existing decoder. Preserve source order, repetitions, original
  spelling, typed hints and half-open UTF-8 byte spans. Ignore malformed words, private keys
  and deprecated relay pointers. Keep Markdown interpretation and display in the consumer.

## Design

`decode` returns one `Nip19` enum. `Npub(PublicKey)`, `Nsec([u8; 32])` and `Note(EventId)`
represent bare values. `Nprofile` carries a public key and relay hints. `Nevent` carries an event
id, relay hints and optional author and kind. `Naddr` carries an identifier, public key, kind and
relay hints. `Nrelay(String)` represents a relay address.

`encode` writes lowercase text, with the required type-0 TLV first, relay hints in their supplied
order, then author and kind where present. `decode` accepts either Bech32 letter case. All
references return structured values and hints; fetching and routing remain with their existing
owners.

`nip27_references(&str)` finds the public key and event references in text and supplies their
source locations to Rust and Swift callers (A9).
