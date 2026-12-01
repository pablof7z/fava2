# Feature Specification: `fava-nip19`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-nip19`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`) plus verbatim user quotes logged in `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/nip19.md`, and `docs/specs/product.md`. No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-nip19` is the sole owner of NIP-19 Bech32 encoding and decoding at the human-facing input and output boundary.

- **Owns**: Encoding and decoding all seven NIP-19 formats (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay`), plus the convenience encoders `Nip19::encode_event(&event, relays)` and `Nip19::encode_pubkey(&public_key, relays)` on top of `fava-primitives` values.
- **Does NOT own**:
  - Internal key or event value types (`fava-primitives` owns `PublicKey`, `EventId`, `Event`, and has zero NIP-19 dependency or methods).
  - Signing or key derivation (`fava-signer-local` owns private-key signing and accepts raw `[u8; 32]` bytes decoded by `fava-nip19`).
  - Relay-list lookup, network fetching, or routing (`fava-routing`, `fava-subscriptions`, and callers supply relay hints; `fava-nip19` never fetches).
  - `nostr:` URI mention formatting (`fava-event-builder` calls `fava-nip19` to format mentions).
  - REPL command syntax or object rendering (`examples/fava-repl/` delegates to `fava-nip19`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns or verbatim user entries in `docs/EXPLICIT_REQUIREMENTS.md`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-09 21:00 | `digdig` `8616/transcript^4` | `nmp` | Prefer `nprofile` when relay hints are available, fall back to `npub` when none are given; never fetch network data while encoding. |
| 2026-07-09 13:26 | `digdig` `10215/transcript^34` (`b27e1870-72fa-4315-b66c-dd5a2e61a6fe`) | `nmp` | A `pubkey<->bech32` encoder/decoder is reusable unit/type conversion owned by the library, not app-local date/UI formatting. |
| 2026-07-28 20:16 & 22:53 | `digdig` `11308/transcript^38`, `^64` (`e818c1a1-a463-4012-8173-16fb56289f5a`) | `nmp` | Bech32 (`npub`, `nevent`, etc.) is strictly outward-facing display/input decoration; nothing internal passes Bech32 around. |
| 2026-10-26 | `docs/EXPLICIT_REQUIREMENTS.md` L368, `docs/specs/nip19.md` L7 (commit `2f1521fd`; live Codex session id/time unrecorded) | `fava-new` | NIP-19 belongs in `fava-nip19`, not `fava-primitives`, and must support all NIP-19 encodings rather than a partial subset. |
| 2026-10-27 10:53–10:55 | `digdig` `48739/transcript^114`, `^214` (`docs/specs/product.md` L1097–1105) | `fava-new` | `fava-nip19` translates `nsec` Bech32 to a private key; public key and private key (not "secret") are always hex/raw internally; `npub`/`nsec` name their Bech32 encodings. |
| 2026-10-27 | `docs/EXPLICIT_REQUIREMENTS.md` L3819, `docs/specs/nip19.md` L23 (live Codex session id/time unrecorded) | `fava-new` | Consumer workflows encode events (`note`/`nevent`/`naddr`) and pubkeys (`npub`/`nprofile`) and decode NIP-19 strings (`naddr1…`, `nevent1…`, etc.) via `fava-nip19`. |
| 2026-10-28 10:15 | `digdig` `48791/transcript^342` (`01a181ef-db13-7233-8deb-49cbf0a40588`) | `fava-new` | `nip19::decode(<nsec>)` produces raw private-key bytes usable by `LocalSigner::from(...)` alongside `nip49::decrypt(...)`. |
| 2026-10-28 13:29 | `digdig` `48789/transcript^1430` (`db811207-3f40-4f03-ae87-698c2e5b1d16`) | `fava-new` | Add `Nip19::encode_event(&event, relays)`: chooses `naddr1…` for `3xxxx` kinds (`30000..=39999`) and `nevent1…` otherwise (replacing `Nip19::nevent()`). |
| 2026-10-28 13:48–13:49 | `digdig` `48789/transcript^1534`, `^1543` (`db811207-3f40-4f03-ae87-698c2e5b1d16`) | `fava-new` | Add `Nip19::encode_pubkey(&public_key, relays)`: returns `npub1…` when `relays` is empty and `nprofile1…` otherwise; declined `.encode()` methods and `From<PublicKey>`/`From<EventId>`. |
| 2026-11-02 08:39 | `digdig` `48909/transcript^1802` | `fava-new` | Reaffirms Bech32 boundary: filters and internal types use hex, never `npub1…` Bech32. |
| 2026-11-05 & 2026-11-06 | `docs/EXPLICIT_REQUIREMENTS.md` L4382, L4406 | `fava-new` | `PublicKey` and `LocalSigner` never return `npub`/`nsec`; Bech32 strings come solely from `fava-nip19`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-nip19/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Encode and decode all seven NIP-19 formats at the input/output boundary (Priority: P1)

A caller converts human-facing NIP-19 Bech32 strings across all seven formats (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay`) into typed internal Rust values (`PublicKey`, 32-byte private key, `EventId`, and structured references with relay hints) and encodes those values back to lowercase Bech32 text, while invalid or non-Bech32 inputs fail decoding.

**Why this priority**: Complete coverage of all NIP-19 formats and strict separation between internal hex/byte keys and outward-facing Bech32 text are the foundational reason `fava-nip19` exists outside `fava-primitives`.

**Independent Test**: Round-trip bare values (`npub`, `nsec`, `note`) and TLV references (`nprofile`, `nevent`, `naddr`, `nrelay`) through `encode` and `decode`, verify published NIP-19 wire vectors and decoded hex/byte representations, and assert invalid/raw-hex inputs return an error.

**Acceptance Scenarios** (`crates/fava-nip19/tests/features/codecs.feature`):

1. **Given** a public key, a 32-byte private key, and an event id, **When** each bare value is encoded with `encode` and decoded with `decode`, **Then** `npub` and `nsec` match the published NIP-19 wire vectors, `note` encodes with prefix `note1`, and decoding recovers the exact typed `PublicKey` (lowercase hex), 32-byte private key, and `EventId` (lowercase hex). *(Maps to `FR-001`, `FR-002`)*
2. **Given** structured `nprofile`, `nevent`, `naddr`, and `nrelay` values (including the published NIP-19 `nprofile` vector and an `nevent` with relay hints, author, and kind), **When** each value is encoded with `encode` and decoded with `decode`, **Then** `nprofile` matches the published NIP-19 wire vector, `nevent`, `naddr`, and `nrelay` produce `nevent1`, `naddr1`, and `nrelay1` text, and decoding each recovers every field intact. *(Maps to `FR-001`)*
3. **Given** a raw 64-character hex private key, a corrupted `npub` checksum, and a Bech32 string with an unknown prefix, **When** each is passed to `decode`, **Then** decoding fails with an error for every invalid input. *(Maps to `FR-005`)*

---

### User Story 2 - Share an event as `naddr1…` or `nevent1…` via `Nip19::encode_event` (Priority: P1)

A caller shares an `Event` with relay hints through `Nip19::encode_event(&event, relays)` without manually copying event fields into `Nip19` variants; `fava-nip19` selects `naddr1…` for addressable `3xxxx` kinds (`30000..=39999`) and `nevent1…` for every other kind, including replaceable kinds outside `30000..=39999`.

**Why this priority**: Pablo explicitly specified `Nip19::encode_event(&event, relays)` and drew the `3xxxx` boundary so apps never repeat field copying or branch on kind themselves.

**Independent Test**: Pass addressable (`30023`), regular (`1`), and replaceable (`10002`) events with relay hints to `Nip19::encode_event` and decode the resulting strings to assert variant choice and preserved fields.

**Acceptance Scenarios** (`crates/fava-nip19/tests/features/shareable_helpers.feature`):

1. **Given** an event of kind `30023` by `alice` with tag `["d", "intro"]`, **When** `Nip19::encode_event` encodes it with relay hints `wss://a.example` and `wss://b.example`, **Then** the encoded text starts with `naddr1` and decodes to `Nip19::Naddr` with identifier `"intro"`, public key `alice`, kind `30023`, and relay hints `wss://a.example`, `wss://b.example`. *(Maps to `FR-003`)*
2. **Given** an event of kind `1` by `alice`, **When** `Nip19::encode_event` encodes it with relay hint `wss://a.example`, **Then** the encoded text starts with `nevent1` and decodes to `Nip19::Nevent` with the event's id, author `alice`, kind `1`, and relay hint `wss://a.example`. *(Maps to `FR-003`)*
3. **Given** a replaceable event of kind `10002` by `alice`, **When** `Nip19::encode_event` encodes it with relay hint `wss://a.example`, **Then** the encoded text starts with `nevent1` and decodes to `Nip19::Nevent` with the event's id, author `alice`, kind `10002`, and relay hint `wss://a.example`. *(Maps to `FR-003`)*

---

### User Story 3 - Share a public key as `npub1…` or `nprofile1…` via `Nip19::encode_pubkey` (Priority: P1)

A caller shares a `PublicKey` with optional relay hints through `Nip19::encode_pubkey(&public_key, relays)`; `fava-nip19` emits `npub1…` when no relay hints are provided and `nprofile1…` carrying the hints in order when hints are provided, without fetching relay data.

**Why this priority**: Mirrors `Nip19::encode_event` under a single rule — hand over the value and its hints, and `fava-nip19` chooses the format.

**Independent Test**: Pass a `PublicKey` with an empty relay list and with two relay hints to `Nip19::encode_pubkey`, and decode both outputs.

**Acceptance Scenarios** (`crates/fava-nip19/tests/features/shareable_helpers.feature`):

1. **Given** `alice`'s public key, **When** `Nip19::encode_pubkey` encodes it with no relay hints, **Then** the encoded text starts with `npub1` and decodes to `Nip19::Npub` for `alice`. *(Maps to `FR-004`)*
2. **Given** `alice`'s public key, **When** `Nip19::encode_pubkey` encodes it with relay hints `wss://b.example` and `wss://a.example`, **Then** the encoded text starts with `nprofile1` and decodes to `Nip19::Nprofile` for `alice` with relay hints `wss://b.example`, `wss://a.example` in order. *(Maps to `FR-004`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (All seven NIP-19 encodings owned by `fava-nip19`)**: `fava-nip19` MUST implement bidirectional `encode(&Nip19)` and `decode(&str)` for all seven NIP-19 formats (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay`), kept in `fava-nip19` rather than `fava-primitives`.
  - Verbatim quotes:
    > "this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs"
    *(2026-10-26, `docs/EXPLICIT_REQUIREMENTS.md` L368, `docs/specs/nip19.md` L7)*
    > "I want the same for nip19 support using fava-nip19 crate with commands like /encode $event1 [note1|nevent1|naddr1] or /encode $bob [npub|nprofile] or /decode naddr1.... /decode nevent1.... etc etc"
    *(2026-10-27, `docs/EXPLICIT_REQUIREMENTS.md` L3819, `docs/specs/nip19.md` L23)*
    > "that's not quite formatting; that's unit/type conversion -- it does belong in a reusable piece of code -- not reimplemented a bunch of times.
    > there's a difference between providing a function that converts a timestamp into a local date (which NMP shouldn't ship; apps should create their own in their rust app code) and a pubkey<->bech32 encoder/decoder"
    *(2026-07-09 13:26 UTC, `digdig` `10215/transcript^34`)*

- **FR-002 (Bech32 boundary and typed hex/raw key values)**: Decoded `Nip19` values MUST hold internal typed keys and ids (`PublicKey`, `EventId`, whose text representation is lowercase hex) and raw 32-byte private key bytes (`[u8; 32]` for `Nsec`, usable directly by `fava-signer-local`), never Bech32 strings.
  - Verbatim quotes:
    > "2. B. But .explicit shouldn't be an npub... npub (any bech32) is outward-facing decoration; internally it should be a pubkey. Nothing internal should use bech32 encoding, bech32 encodings are to show something to the user or to receive something from a user (e.g. \"this is user npub1....\" (displaying something to the external user), or the app saying nmp \"load nevent1....\" (because the user copy-pasted an nevent1))"
    *(2026-07-28 20:16 UTC, `digdig` `11308/transcript^38`, `docs/specs/product.md` L69)*
    > "public key is ALWAYS hex
    > secret key is ALWAYS hex (and should be called \"private key\", not \"secret\")
    >
    > nsec => bech32 private key
    > npub => bech32 public key"
    *(2026-10-27 10:55 UTC, `digdig` `48739/transcript^214`, `docs/specs/product.md` L1099–1103)*
    > "can we do LocalSigner::from(nip19::decode(<nsec>)) so that it also works with LocalSigner::from(nip49::decrypt(<ncryptsec>, <password>)) ?"
    *(2026-10-28 10:15 UTC, `digdig` `48791/transcript^342`, `docs/EXPLICIT_REQUIREMENTS.md` L689)*

- **FR-003 (`Nip19::encode_event(&event, relays)` chooses `naddr1…` for `3xxxx` kinds and `nevent1…` otherwise)**: `Nip19::encode_event(&event, relays)` MUST return `naddr1…` carrying the event's coordinate (`d` tag identifier, author public key, kind) and relay hints for addressable kinds `30000..=39999`, and `nevent1…` carrying the event id, author public key, kind, and relay hints for every other kind (including replaceable kinds outside `30000..=39999`).
  - Verbatim quote:
    > "yes: Nip19::encode_event(&event, relays) -- Nip19::encode_event determines whether to use nevent1 or naddr1 (3xxxx kind), hence the name instead of Nip19::nevent()"
    *(2026-10-28 13:29 UTC, `digdig` `48789/transcript^1430`, `docs/EXPLICIT_REQUIREMENTS.md` L375)*

- **FR-004 (`Nip19::encode_pubkey(&public_key, relays)` chooses `npub1…` vs `nprofile1…`)**: `Nip19::encode_pubkey(&public_key, relays)` MUST return `npub1…` when `relays` is empty and `nprofile1…` carrying the public key and relay hints in order when `relays` is non-empty, without performing any network lookup.
  - Verbatim quotes:
    > "maybe encode_event and encode_pubkey ?
    > or $event.encode() and $bob.encode() ?"
    *(2026-10-28 13:48 UTC, `digdig` `48789/transcript^1534`)*
    > "yes, add encode_pubkey"
    *(2026-10-28 13:49 UTC, `digdig` `48789/transcript^1543`, approving agent's proposal `npub1… when relays is empty, else nprofile1…`; `docs/EXPLICIT_REQUIREMENTS.md` L383)*
    > "don't go fetching for this data when encoding an npub/nprofile -- if we happen to have that info use it with an nprofile encoding; if we don't have a relay hint to add just use an npub then."
    *(2026-06-09 21:00 UTC, `digdig` `8616/transcript^4`)*

- **FR-005 (Reject invalid or non-Bech32 input on `decode`)**: `decode(&str)` MUST fail with `Err(Error)` on non-Bech32 text (such as raw 64-character hex keys), invalid Bech32 checksums, and unknown NIP-19 prefixes.
  - Verbatim quote (observing `fava-nip19` rejecting raw hex while translating `nsec` Bech32):
    > "this should have use fava-nip19 to translate the nsec bech32 encoded to a private key
    > ...
    > error: Error(\"NIP-19 text has invalid Bech32 encoding or checksum\")"
    *(2026-10-27 10:53 UTC, `digdig` `48739/transcript^114`)*

### Key Entities

- **`Nip19`**: Enum of decoded NIP-19 values: `Npub(PublicKey)`, `Nsec([u8; 32])`, `Note(EventId)`, `Nprofile { public_key, relays }`, `Nevent { id, relays, author, kind }`, `Naddr { identifier, public_key, kind, relays }`, and `Nrelay(String)`.
- **`encode(&Nip19) -> Result<String, Error>` / `decode(&str) -> Result<Nip19, Error>`**: The bidirectional NIP-19 codec functions.
- **`Nip19::encode_event(&Event, relays) -> Result<String, Error>`**: Shareable event encoder selecting `naddr1…` for kinds `30000..=39999` and `nevent1…` otherwise.
- **`Nip19::encode_pubkey(&PublicKey, relays) -> Result<String, Error>`**: Shareable public-key encoder selecting `npub1…` when `relays` is empty and `nprofile1…` otherwise.
- **`Error`**: Codec error returned when encoding or decoding fails.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-nip19` or encoded in its BDD suite:

- **NIP-19 methods or dependency on `fava-primitives` (`PublicKey`, `EventId`, `Event`)**: Rejected 2026-10-26 (`docs/EXPLICIT_REQUIREMENTS.md` L368). `fava-primitives` stays Bech32-free.
- **`Nip19::nevent()`, `$event.encode()`, `$bob.encode()`, `From<PublicKey> for Nip19`, and `From<EventId> for Nip19`**: Declined 2026-10-28 (`48789/transcript^1430`, `^1501`–`^1543`) in favor of `Nip19::encode_event` and `Nip19::encode_pubkey` as the single door for sharing events and public keys.
- **Returning `npub`/`nsec` from `PublicKey` or `LocalSigner`, or using Bech32 internally (e.g. in filters)**: Rejected 2026-07-28 (`11308/transcript^38`, `^64`), 2026-10-27 (`48739/transcript^214`), 2026-11-02 (`48909/transcript^1802`), and 2026-11-05/06 (`docs/EXPLICIT_REQUIREMENTS.md` L4382, L4406).
- **Network fetching, kind `10002` relay-list lookups, routing, or signing**: Excluded by SRP and 2026-06-09 (`8616/transcript^4`); `fava-nip19` is a pure codec depending only on `fava-primitives` and `bech32`.
- **`nostr:` URI prefix handling (`nostr:npub1…`, `nostr:nevent1…`)**: Mention/URI formatting lives in `fava-event-builder` (`content!`) and NIP-21 consumers; `fava-nip19` encodes and decodes bare NIP-19 Bech32 strings.
- **REPL commands (`/encode`, `/decode`) or REPL object serialization**: Live in `examples/fava-repl/` (`docs/specs/nip19.md` A6).
- **Calling private keys "secret"**: Replaced by "private key" on 2026-10-27 (`48739/transcript^214`).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-nip19/src/lib.rs` and are covered by unit tests (`crates/fava-nip19/src/tests.rs`), **not** by BDD, because they were decided by agents rather than explicitly specified by Pablo:

1. **Addressable `3xxxx` event without a `d` tag in `Nip19::encode_event` (`docs/specs/nip19.md` A7)**:
   - *Current code*: Uses `Event::coordinate()`, which treats a missing `d` tag as the empty identifier `""` (matching NIP-01), so `encode_event` succeeds with `identifier: ""`.
   - *Provenance*: Flagged by the agent on 2026-10-28 (`48789/transcript^1446`, `^1472`) as an agent-left detail; Pablo did not explicitly choose between empty identifier and error.
2. **Relay hint preservation without URL normalization or deduplication (`docs/specs/nip19.md` A3)**:
   - *Current code*: Relay hints are stored as plain `String`s preserving spelling, letter case, order, and duplicates verbatim.
   - *Provenance*: Agent-chosen in `docs/specs/nip19.md` A3.
3. **No secp256k1 curve validation on `Nip19::Nsec([u8; 32])` (`docs/specs/nip19.md` A2)**:
   - *Current code*: `decode` checks only that an `nsec` payload is 32 bytes; scalar validity is left to `fava-signer-local`.
   - *Provenance*: Agent-chosen in `docs/specs/nip19.md` A2 (consistent with Pablo's SRP / minimal-validation rules, but never specified for `fava-nip19`).
4. **Reference `kind` width (`u32`) vs `Event::kind` (`u16`) (`docs/specs/nip19.md` A2)**:
   - *Current code*: `Nevent::kind` is `Option<u32>` and `Naddr::kind` is `u32`, preserving NIP-19's 4-byte unsigned integer TLV independently of `Event`'s `u16`.
   - *Provenance*: Agent-chosen in `docs/specs/nip19.md` A2.
5. **Low-level Bech32 and TLV wire rules (`docs/specs/nip19.md` A3–A4)**:
   - *Current code*: Uses original Bech32 (rejects Bech32m), rejects nonzero/excessive SegWit padding, lifts `bech32`'s 1023-character code limit without enforcing NIP-19's recommended 5000-character app limit, rejects TLV values over 255 bytes on encode, accepts uppercase or lowercase on decode while emitting lowercase on encode, ignores unknown or inapplicable TLV fields, uses the first occurrence of singular TLVs (`0`, `2`, `3`), and rejects truncated headers/values, missing required TLVs, wrong-size keys/ids/kinds, or non-UTF-8 text fields.
   - *Provenance*: Agent-chosen protocol details in `docs/specs/nip19.md` A3–A4, tested exhaustively in `crates/fava-nip19/src/tests.rs`.
6. **Deprecated `nrelay` retention (`docs/specs/nip19.md` A2–A3)**:
   - *Current code*: Supported as `Nip19::Nrelay(String)` with a type-0 UTF-8 TLV under Pablo's 2026-10-26 "ALL encodings" ruling (and included in BDD Scenario 2).
   - *Open note*: NIP-19 marks `nrelay` deprecated; if Pablo later wants deprecated encodings dropped, `Nrelay` can be removed without affecting the other six formats.
7. **Swift UniFFI projection (`crates/fava-nip19/src/uniffi.rs`)**:
   - *Current code*: Behind the optional `uniffi` Cargo feature, exports `Nip19`, `Nip19Error`, `encode`, `decode`, `encodeEvent`, and `encodePubkey` for Swift.
   - *Provenance*: Part of the cross-crate Swift bindings pipeline (`docs/specs/swift-bindings.md`), outside Rust-level `fava-nip19` BDD.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-005`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-nip19/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented edge cases, unit-test wire-padding details, or out-of-crate responsibilities.
- **SC-003**: `fava-nip19` retains dependencies only on `fava-primitives` and `bech32` (plus optional `uniffi`/`fava-uniffi` behind the `uniffi` feature), with zero network, routing, or signing dependencies.
- **SC-004**: Both Cargo (`cargo test -p fava-nip19 --test bdd`, `cargo test -p fava-nip19`) and Bazel (`//crates/fava-nip19:bdd`) targets are wired and pass cleanly.
