# Feature Specification: `fava-primitives`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-primitives`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/primitives.md`, `docs/specs/product.md`, and `docs/specs/boundaries.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-primitives` sits at the bottom of the workspace dependency graph and defines the owned Nostr value types and pure NIP-01 rules shared by every crate in `fava2`, with zero dependency on the external `nostr` crate and zero dependencies on other `fava-*` crates.

- **Owns**:
  - Owned Nostr core value types (`Event`, `EventId`, `PublicKey`, `Signature`, `Tag`, `Tags`, `SingleLetterTag`, `Timestamp`, `Coordinate`, `RelayUrl`, `FilterSnapshot`, `PreparedEvent`, `Decrypted`, `ParseError`, `VerifyError`) with no I/O, no policy, and no external `nostr` crate conversions.
  - Plain numeric `u16` event kinds, baseline `KIND_*` constants, and `is_replaceable`, `is_ephemeral`, and `is_addressable` helper functions.
  - `Event` with `sig: Option<Signature>` (unsigned until signed externally), canonical NIP-01 `compute_id` (SHA-256 over `[0, pubkey, created_at, kind, tags, content]`), `Event::verify` (id, signature presence, and BIP-340 Schnorr signature verification), and `Event::coordinate()`.
  - Hex-only textual representation for `PublicKey`, `EventId`, and `Signature`.
  - Under-validating `Tag` / `Tags` parsing and standard constructors, full ASCII `SingleLetterTag` (`a`–`z`, `A`–`Z`), and root mapping functions (`ids`, `authors`, `event_ids`, `public_keys`, `coordinates`, `hashtags`, `identifier`) that skip malformed tag values.
  - `FilterSnapshot` NIP-01 filter representation, JSON serialization, and `matches_filter` / `PreparedEvent::matches`.
  - `RelayUrl` WebSocket (`ws` / `wss`) parsing and URL normalization for equality and deduplication.
  - `Coordinate` (`<kind>:<pubkey>:<identifier>`) representation, formatting, and parsing.
- **Does NOT own**:
  - Event construction DSL, JSON drafts, or finalization (`fava-event-builder` owns `EventBuilder` and `EventBuilderExt`).
  - Private keys, key generation, BIP-340 signing, or encryption/decryption (`fava-signer`, `fava-signer-local`, and `fava` own those; `Decrypted` here is a plain data holder with no crypto).
  - Bech32 / NIP-19 encoding or decoding (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay` belong exclusively to `fava-nip19`).
  - Reactive/live `Filter` handles (`fava` and `fava-observations` own the app-facing `Filter`).
  - Protocol-specific kind constants or protocol tag semantics (kind `10009` belongs to `fava-simple-groups`, kind `10000` to mutes, NIP-65 `r`-tag markers to `fava-router-outbox`, strict lowercase-only follow parsing to `fava-follows`, etc.).
  - Verification policy (where/when to verify belongs to the ingest boundary in `fava-events`; `fava-primitives` only supplies the pure `Event::verify` check).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-05-28 09:01 | Codex `019e6da2-c948-77e2-ae69-d684f04b82e5` (`docs/specs/boundaries.md` L247) | `nmp` | Core must not hardcode client-specific kinds; Nostr values stay kind-agnostic. |
| 2026-07-28 20:16 & 22:53 | `digdig` `11308/transcript^38`, `^64` (`e818c1a1-a463-4012-8173-16fb56289f5a`) | `nmp` | Nothing internal uses Bech32; `npub`/Bech32 is outward-facing user display/input only; apps must be able to provide arbitrary tags and `created_at`. |
| 2026-08-12 15:00 | Codex `019ff067-4650-7720-9526-4a9bb2c3e9b7` (`docs/specs/product.md` L138) | `nmp` | Relay URL canonicalization and deduplication belong in a lower-level primitive, not duplicated across higher-level APIs. |
| 2026-08-12 15:52 | `digdig` `17541/transcript^10872` | `nmp` | Real events arrive with broken `p` tags (e.g. `["p", "_@f7z.io"]`); typed extraction must discard malformed entries cleanly. |
| 2026-08-17 15:15 | Claude `1a41c8d1-2303-4932-9eb3-76e98c9f111d` (`docs/specs/boundaries.md` L37) | `nmp` | Signature verification happens once at event ingest, not repeatedly across layers. |
| 2026-08-26 12:52 | Pi `01a03010-045c-7aeb-b3c1-9c0876893281` (`docs/specs/product.md` L461) | `fava-old` | Always err on the side of validating less rather than over-validating; no invented limits. |
| 2026-09-02 05:12 | Claude `034e23e7-a971-407d-9e19-00326637f8f9` (`docs/specs/product.md` L573) | `fava-old` | Rather under-validate than over-validate, always. |
| 2026-09-03 08:14 & 08:18 | Claude `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74` (`docs/specs/product.md` L670–678) | `fava-new` | Event signature matters for the protocol; malformed tags do not — code must keep broken tags untouched while extracting valid entries. |
| 2026-10-10 09:31 | Pi `01a11608-2203-76b7-adb6-4872f2b835b2` (`docs/EXPLICIT_REQUIREMENTS.md` L125–140) | `fava-new` | No `VerifiedEvent` type baking one crate's eligibility policy into the shared event type. |
| 2026-10-25 19:08 | `digdig` `48301/transcript^107` (`3aa6a465-d46e-4b43-b7b6-515d62420acc`) | `fava-new` | Drop the external `nostr` crate completely and own all Nostr types internally without conversions. |
| 2026-10-25 | `digdig` `48301/transcript^201`, `^234` (`3aa6a465`) | `fava-new` | `Event` starts unsigned (`sig` absent) with canonical id computed; signing is a separate action; no `Keys` signing pathway in primitives. |
| 2026-10-26 | `digdig` `48301/transcript^522`, `^721` (`3aa6a465`) | `fava-new` | Only `fava-signer-local` tests validity of produced signatures; `SingleLetterTag` must accept and index every ASCII letter (including lowercase `x`, uppercase `Y`, `Z`). |
| 2026-10-26 | `docs/specs/primitives.md` L42 (`docs/EXPLICIT_REQUIREMENTS.md` L368) | `fava-new` | All NIP-19 / Bech32 encodings belong in `fava-nip19`, not `fava-primitives`. |
| 2026-10-26 | `digdig` `48553/transcript^124` (`docs/EXPLICIT_REQUIREMENTS.md` L266) | `fava-new` | `fava-primitives` owns computing the event id; `fava-event-builder` owns the draft DSL and finalization. |
| 2026-10-27 10:55 | `digdig` `48739/transcript^214` (`docs/specs/primitives.md` L53–57) | `fava-new` | Public key is ALWAYS hex; private key is ALWAYS hex and called `"private key"`, never `"secret"`; `npub`/`nsec` name Bech32 forms. |
| 2026-11-02 08:39 | `digdig` `48909/transcript^1802` | `fava-new` | Filters use hex for authors and similar fields, never Bech32 (`npub1...`). |
| 2026-11-02 & 11-03 | `digdig` `48999/transcript^112`, `^224`, `^313` | `fava-new` | App-facing reactive `Filter` lives outside `fava-primitives`; one-instant `FilterSnapshot` stays unexported from `fava`. |
| 2026-11-04 | `docs/specs/primitives.md` L68–70; `digdig` `49094/transcript^3808`, `^4066`, `^4128` (`8e21731b-60c2-40e5-b578-f0480060d412`) | `fava-new` | Remove the `Kind` wrapper type completely: kinds are plain `u16` numbers with `const KIND_*` constants and `is_*()` helper functions; provide root mapping functions (`event_ids`, `authors`, `public_keys`, etc.) for `flat_map`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly grounded in verified Pablo statements are encoded in the executable BDD suite (`crates/fava-primitives/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Owned Nostr events, hex identifiers, canonical IDs, and verification (Priority: P1)

A caller represents signed and unsigned Nostr events with one owned `Event` type (`sig: Option<Signature>`), computes canonical NIP-01 SHA-256 event IDs, verifies events (id match, signature presence, and BIP-340 Schnorr signature), and parses/formats public keys and event IDs strictly as hex with zero external `nostr` crate or Bech32 mixing.

**Why this priority**: Every crate in `fava2` exchanges `Event`, `EventId`, `PublicKey`, and `Signature` directly without conversion layers.

**Independent Test**: Construct an unsigned `Event`, compute its canonical NIP-01 id, verify `VerifyError::Unsigned` before signing, verify a real signed corpus event succeeds, tamper with content (`VerifyError::Id`) and signature (`VerifyError::Signature`), and parse hex vs `npub` into `PublicKey`.

**Acceptance Scenarios** (`crates/fava-primitives/tests/features/events_and_hex.feature`):

1. **Given** an unsigned event of kind `1` by `alice` at creation time `1700000000` with content `"hello nostr"` and tag `["t", "nostr"]`, **When** its canonical NIP-01 id is computed, **Then** the computed id matches the SHA-256 of its NIP-01 serialization `[0, pubkey, created_at, kind, tags, content]`, the event has no signature, and verifying it fails as unsigned. *(Maps to `FR-001`, `FR-002`)*
2. **Given** a signed event parsed from the real relay corpus, **Then** verifying the event succeeds; **When** its content is tampered to `"altered"`, **Then** verifying fails with an id mismatch; **When** its content is restored and its signature is corrupted, **Then** verifying fails with an invalid signature. *(Maps to `FR-002`)*
3. **Given** a 64-character hex public key in uppercase, **When** parsed as a `PublicKey`, **Then** parsing succeeds and renders as lowercase hex; **When** the Bech32 string `"npub10elfcs4fr0l0r8af98jlmgdh9c8tcxjvz9qkw038js35mp4dma8qzvjptg"` is parsed as a `PublicKey`, **Then** parsing fails. *(Maps to `FR-003`)*

---

### User Story 2 - Plain numeric kinds and event coordinates (Priority: P1)

A caller works with event kinds directly as plain `u16` numbers using `KIND_*` constants and `is_replaceable` / `is_ephemeral` / `is_addressable` helper functions (with no `Kind` wrapper), and derives or parses NIP-01 `Coordinate` addresses (`<kind>:<pubkey>:<identifier>`) for replaceable and addressable events.

**Why this priority**: Pablo explicitly banned wrapping plain numeric kinds in a `Kind` newtype; every filter, event, and coordinate operates directly on `u16`.

**Independent Test**: Assert baseline `KIND_*` constant numbers, kind-class helper outputs across ordinary/replaceable/ephemeral/addressable ranges, `Event::coordinate()`, and `Coordinate` string round-trip.

**Acceptance Scenarios** (`crates/fava-primitives/tests/features/kinds_and_coordinates.feature`):

1. **Given** the baseline kind constants `KIND_METADATA`, `KIND_TEXT_NOTE`, `KIND_CONTACT_LIST`, `KIND_EVENT_DELETION`, `KIND_COMMENT`, and `KIND_RELAY_LIST`, **Then** their `u16` values are `0`, `1`, `3`, `5`, `1111`, and `10002`, and `is_replaceable` / `is_ephemeral` / `is_addressable` classify kinds `0`, `1`, `3`, `10002`, `20000`, and `30023` into their NIP-01 classes. *(Maps to `FR-004`)*
2. **Given** an addressable event of kind `30023` by `alice` with tag `["d", "my-article"]`, **Then** its coordinate is `"30023:{alice}:my-article"` and parsing that string round-trips to kind `30023`, author `alice`, and identifier `"my-article"`; **Given** a replaceable event of kind `0` by `alice`, **Then** its coordinate is `"0:{alice}:"`; **Given** an ordinary event of kind `1` by `alice`, **Then** it has no coordinate. *(Maps to `FR-004`, `FR-008`)*

---

### User Story 3 - Under-validating tags, full ASCII single-letter tags, and mapping functions (Priority: P1)

A caller attaches arbitrary and even malformed tags to events without over-validation, builds standard NIP-01 tags with constructors, indexes any ASCII single-letter tag (`a`–`z`, `A`–`Z`), and extracts well-formed typed values from an event via root mapping functions (`ids`, `authors`, `event_ids`, `public_keys`, `coordinates`, `hashtags`, `identifier`) while skipping broken entries.

**Why this priority**: Real-world Nostr events frequently carry malformed or unknown tags; preserving raw tags while extracting clean typed values powers reactive composition (`flat_map`) without rejecting broken events.

**Independent Test**: Build an event mixing valid `p`/`e`/`a`/`t`/`d` tags with broken values (`["chocolate is nice!"]`, `["p", "_@f7z.io"]`, `["p", "relay1.com"]`, `["e", "not-hex"]`), verify all tags are preserved and each root extractor returns only well-formed typed items; test standard `Tag` constructors and lowercase/uppercase single-letter tag filtering (`x`, `Y`, `Z`).

**Acceptance Scenarios** (`crates/fava-primitives/tests/features/tags_and_mapping.feature`):

1. **Given** an unsigned event of kind `3` by `alice` carrying valid `p`, `e`, `a`, `t`, `d` tags alongside malformed tags `["chocolate is nice!"]`, `["p", "_@f7z.io"]`, `["p", "relay1.com"]`, `["e", "not-hex"]`, and `["a", "not-a-coord"]`, **Then** the event preserves all `11` tags in order, `public_keys` yields `[alice, bob]`, `event_ids` yields `[event1]`, `coordinates` yields `["30023:{alice}:post"]`, `hashtags` yields `["nostr"]`, `identifier` yields `"slug"`, `ids` yields the event's own id, and `authors` yields `[alice]`. *(Maps to `FR-005`)*
2. **When** standard tags are built via `Tag::event`, `Tag::public_key`, `Tag::identifier`, `Tag::hashtag`, `Tag::expiration`, and `Tag::coordinate`, **Then** they produce the expected NIP-01 string arrays. *(Maps to `FR-005`)*
3. **Given** an unsigned event of kind `1` by `alice` with tags `["x", "lower-val"]`, `["Y", "upper-y"]`, and `["Z", "upper-z"]`, **Then** filtering on single-letter tags `x`, `Y`, and `Z` matches their respective values, while filtering on lowercase `y` does not match uppercase `Y`. *(Maps to `FR-006`)*

---

### User Story 4 - Filter matching, NIP-01 filter serialization, and RelayUrl normalization (Priority: P1)

A caller constructs a `FilterSnapshot` using plain `u16` kinds, hex authors/ids, time bounds, and single-letter tag constraints, serializes it to NIP-01 JSON, evaluates events with `matches_filter` and `PreparedEvent::matches` (with an empty author set matching nothing rather than everything), and parses `RelayUrl` values that normalize scheme, host, default port, and trailing slash into one canonical key.

**Why this priority**: Consistent filter matching and relay URL canonicalization at the bottom layer prevent duplicated normalization and broken queries across relays, stores, and observations.

**Independent Test**: Match an event against matching and non-matching `FilterSnapshot`s (both directly and via `PreparedEvent`), serialize a filter to NIP-01 JSON, verify an empty `authors` filter matches nothing, and parse equivalent `ws`/`wss` URLs vs non-WebSocket schemes.

**Acceptance Scenarios** (`crates/fava-primitives/tests/features/filters_and_relay_urls.feature`):

1. **Given** an unsigned event of kind `1` by `alice` at creation time `1500` with content `"hi"` and tag `["t", "nostr"]`, **When** matched against a filter with kinds `[1, 6]`, author `alice`, hashtag `"nostr"`, since `1000`, until `2000`, and limit `0`, **Then** it matches via both `matches_filter` and `PreparedEvent::matches`, serializes to NIP-01 JSON with hex authors, numeric kinds, and `"#t"`, and fails to match filters with kind `7`, author `bob`, or since `1501`. *(Maps to `FR-007`)*
2. **Given** an unsigned event of kind `1` by `alice` at creation time `1500`, **When** matched against a filter with kind `1` and an empty authors list, **Then** the filter does not match the event directly or via `PreparedEvent`. *(Maps to `FR-007`)*
3. **When** `"wss://relay.example"`, `"WSS://Relay.Example:443/"`, and `"wss://relay.example/"` are parsed as `RelayUrl`, **Then** all three compare equal and deduplicate to `1` unique relay; `"https://relay.example"` fails to parse; and `"ws://127.0.0.1:7777"` parses successfully. *(Maps to `FR-009`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Owned Nostr values with zero external `nostr` crate)**: `fava-primitives` MUST own Nostr's core value types (`Event`, `EventId`, `PublicKey`, `Signature`, `Tag`, `Tags`, `SingleLetterTag`, `Timestamp`, `Coordinate`, `RelayUrl`, `FilterSnapshot`) directly with no dependency on the external `nostr` crate and no `UnsignedEvent` / `VerifiedEvent` split types.
  - Verbatim quotes:
    > "I think we should not use any of it and gain the flexibility of owning all of this without conversions -- plan it out"
    *(2026-10-25 19:08 UTC, `digdig` `48301/transcript^107`, `docs/specs/primitives.md` L11)*
    > "This is just an example, don't think that this feedback applies only to this VerifiedEvent -- what I'm pointing at is that responsibilities need to be owned much more cleanly by the different crates."
    *(2026-10-10 09:31 UTC, Pi `01a11608-2203-76b7-adb6-4872f2b835b2`, `docs/specs/product.md` L988)*

- **FR-002 (`Event` with optional signature, canonical NIP-01 ID computation, and verification)**: `Event` MUST carry `sig: Option<Signature>` (`None` until signed), provide canonical NIP-01 SHA-256 ID computation (`compute_id` / `Event::compute_id`), and provide `Event::verify` checking the id, presence of signature, and BIP-340 Schnorr signature.
  - Verbatim quotes:
    > "setting pubkey, computing id makes sense; signing because of .finalize() doesn't -- signing should be an explicit .sign() action imo and event builder shouldn't be involved imo ... raw_event.sig -> no signature yet ... raw_event.sig -> signature"
    *(2026-10-25, `digdig` `48301/transcript^201`)*
    > "it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event"
    *(2026-10-26, `digdig` `48553/transcript^124`, `docs/specs/primitives.md` L47)*
    > "validating if an event has the right nostr signature is important for the protocol."
    *(2026-09-03 08:14 UTC, Claude `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, `docs/specs/product.md` L672)*

- **FR-003 (Hex-only public keys and event IDs; no Bech32 in `fava-primitives`)**: `PublicKey` and `EventId` MUST parse and serialize strictly as hexadecimal strings (lowercase on output) and MUST NOT accept or emit Bech32 (`npub`, `nsec`, `note`, etc.), which lives exclusively in `fava-nip19`.
  - Verbatim quotes:
    > "public key is ALWAYS hex
    > secret key is ALWAYS hex (and should be called \"private key\", not \"secret\")
    >
    > nsec => bech32 private key
    > npub => bech32 public key"
    *(2026-10-27 10:55 UTC, `digdig` `48739/transcript^214`, `docs/specs/primitives.md` L53–57)*
    > "this should be implemented in fava-nip19, not on fava-primitives; and it should support ALL fucking encodings... not just a couple.... ffs"
    *(2026-10-26, `docs/specs/primitives.md` L42)*
    > "Nothing internal should use bech32 encoding, bech32 encodings are to show something to the user or to receive something from a user"
    *(2026-07-28 20:16 UTC, `digdig` `11308/transcript^38`, `docs/specs/product.md` L69)*

- **FR-004 (Plain numeric `u16` kinds with constants and `is_*` helpers)**: Event kinds MUST be plain `u16` integers with `const KIND_*` constants and `is_replaceable`, `is_ephemeral`, and `is_addressable` helper functions, with no `Kind` wrapper type.
  - Verbatim quotes:
    > "a filter's kinds().... can't it just be a number or array of numbers? insstead of having to do kinds(Kind::from(<actual-number>)) -- is there any benefit from having that `Kind` type at all?
    >
    > no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1...."
    *(2026-11-04, `docs/specs/primitives.md` L68–70)*
    > "2. an agent is removing `Kind` type; I want just .kinds(6) or kinds(KIND_TEXT_NOTE)"
    *(2026-11-04, `digdig` `49094/transcript^4066`)*

- **FR-005 (Under-validating tags, standard tag constructors, and root value extractors)**: `Tag` / `Tags` MUST preserve arbitrary and malformed tags without over-validating, provide constructors for standard NIP-01 tags, and expose root mapping functions (`ids`, `authors`, `event_ids`, `public_keys`, `coordinates`, `hashtags`, `identifier`) that extract well-formed typed values while discarding malformed entries.
  - Verbatim quotes:
    > "validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them (i.e. if a kind:3 has tags [ [\"p\", \"pubkey\"], [ \"chocolate is nice!\" ], [ \"p\", \"relay1.com\" ], [ \"p\", \"pubkey2\" ] ] and content \"I like fruit\", if we need to read from the crate that implements support for follows (fava-follows) the list of pubkeys followed by that event we would see \"pubkey\", \"pubkey2\""
    *(2026-09-03 08:14 UTC, Claude `6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`, `docs/specs/product.md` L673)*
    > "for example kinds:[3], authors:[$currentPubkey] might come (and does come) with broken pubkeys like [ \"p\", \"_@f7z.io\" ] from broken clients"
    *(2026-08-12 15:52 UTC, `digdig` `17541/transcript^10872`)*
    > "the immediate thing would be to have wrappers on common patterns like \"extract all 'e' tags, uniq() them\"."
    > "3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors)"
    > "these proposal lgtm"
    *(2026-11-04, `digdig` `49094/transcript^3808`, `^4066`, `^4128`)*

- **FR-006 (Full ASCII `SingleLetterTag` indexing)**: `SingleLetterTag` MUST accept and match any single ASCII letter (lowercase `a`–`z` and uppercase `A`–`Z`, case-sensitively), not a hardcoded subset.
  - Verbatim quote:
    > "and about fucking SingleLetterTag: obviously lowercase x and uppercase Y and Z are valid tags that need to be indexed, what kind of fucking retarded question is this?"
    *(2026-10-26, `digdig` `48301/transcript^721`)*

- **FR-007 (NIP-01 `FilterSnapshot` matching, hex serialization, and empty-set refusal)**: `FilterSnapshot` MUST serialize to NIP-01 JSON using hex authors/ids and numeric kinds, match events via `matches_filter` and `PreparedEvent::matches` (ignoring `limit`), and treat an empty `authors` constraint as matching no events rather than an unrestricted wildcard.
  - Verbatim quotes:
    > "btw \"authors: [\"npub1...\"] --- that's an invalid filter; authors and stuff like that uses hex; not bech32 encoding"
    *(2026-11-02 08:39 UTC, `digdig` `48909/transcript^1802`)*
    > "let filter = Filter::new().kinds(1).authors(current_account_follows)"
    *(2026-11-02, `digdig` `48999/transcript^112`)*
    *(Empty author set never acting as an unrestricted wildcard comes from the 2026-09-06 user agreement in `docs/EXPLICIT_REQUIREMENTS.md` L611–613: "no selected account means no matching authors, never an unrestricted query".)*

- **FR-008 (`Coordinate` addressing for replaceable and addressable events)**: `Event::coordinate()` MUST produce `<kind>:<pubkey>:<identifier>` for replaceable (empty identifier) and addressable (first `d` tag value, or empty) events and `None` for ordinary/ephemeral events, and `Coordinate` MUST parse and format `<kind>:<pubkey>:<identifier>` using plain `u16` kind and hex `PublicKey`.
  - Grounded in `FR-001`, `FR-003`, `FR-004` (`48301/transcript^107`, `48739/transcript^214`, `docs/specs/primitives.md` L68–70 & A7/A21).

- **FR-009 (`RelayUrl` WebSocket parsing and canonical deduplication)**: `RelayUrl` MUST accept `ws` and `wss` URLs, reject non-WebSocket schemes, and normalize equivalent URLs (scheme case, host case, default port, trailing slash) so they compare and hash equal at the primitive layer.
  - Verbatim quote:
    > "Refusing emptiness, canonicalizing & deduping should belong in lower layers (i.e. it doesn't make sense to canonicalize and dedup both at the nmp.groups() and at the nmp.publish() and everywhere else that takes an array of relays; it belongs in a lower level primitive where REQing and EVENTing converge)."
    *(2026-08-12 15:00 UTC, Codex `019ff067-4650-7720-9526-4a9bb2c3e9b7`, `docs/specs/product.md` L138)*

### Key Entities

- **`Event`**: Owned Nostr event `{ id: EventId, pubkey: PublicKey, created_at: Timestamp, kind: u16, tags: Tags, content: String, sig: Option<Signature> }`.
- **`EventId`, `PublicKey`, `Signature`**: Fixed-size byte values (32, 32, and 64 bytes) with hex-only text/JSON representation.
- **`Tag`, `Tags`, `SingleLetterTag`**: Non-empty string arrays, ordered tag lists, and single ASCII letter tag names (`a`–`z`, `A`–`Z`).
- **`Timestamp`**: Whole Unix seconds (`u64`).
- **`Coordinate`**: `{ kind: u16, public_key: PublicKey, identifier: String }`.
- **`RelayUrl`**: Normalized `ws`/`wss` WebSocket URL.
- **`FilterSnapshot`, `PreparedEvent`**: One-instant NIP-01 subscription filter and reusable pre-indexed event view for filter matching.
- **`Decrypted`**: Plain `{ event: Event, plaintext: String }` pair passed from `fava.decrypt` to higher crates without adding signer dependencies.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-primitives` or encoded in its BDD suite:

- **External `nostr` crate dependency**: Dropped 2026-10-25 (`48301/transcript^107`). No crate in `fava2` depends on `nostr`.
- **Bech32 / NIP-19 encoding (`npub`, `nsec`, `note`, `nprofile`, `nevent`, `naddr`, `nrelay`)**: Moved to `fava-nip19` on 2026-10-26 (`docs/specs/primitives.md` L42; `11308/transcript^38`, `^64`; `48739/transcript^214`). `fava-primitives` has zero `bech32` dependency.
- **`Kind` newtype wrapper (`Kind::from`, `Kind::Custom`, `Kind::TEXT_NOTE`)**: Deleted 2026-11-04 (`docs/specs/primitives.md` L68–70; `49094/transcript^4066`). Kinds are plain `u16` values.
- **`"secret"` naming and private keys / `Keys` signing pathway**: `"secret"` was rejected in favor of `"private key"` on 2026-10-27 (`48739/transcript^214`), and `Keys` / signing inside `fava-primitives` was rejected on 2026-10-25 (`48301/transcript^234`). Private keys and BIP-340 signing live in `fava-signer-local`.
- **Protocol-specific kind constants and protocol tag decoders**: Kind `10009` belongs to `fava-simple-groups`, kind `10000` to mutes, NIP-65 `r`-tag read/write markers to `fava-router-outbox`, strict lowercase-only follow parsing to `fava-follows`, NIP-42 auth to `fava-auth` (`019e6da2` 2026-05-28; `01a03010` 2026-08-24; `48301/transcript^522`).
- **`EventBuilder` / draft DSL and JSON draft parsing**: Moved to `fava-event-builder` on 2026-10-26 (`48553/transcript^124`).
- **`UnsignedEvent` / `VerifiedEvent` split event types**: Rejected (`01a11608` 2026-10-10; `48301/transcript^201`); one `Event` type carries `sig: Option<Signature>`.
- **Defensive over-validation, arbitrary bounds, and `FilterSnapshot` `search` / `Deserialize`**: Rejected (`01a03010` 2026-08-26; `034e23e7` 2026-09-02; `6f0b5ae4` 2026-09-03; `docs/specs/primitives.md` A12).
- **Re-verifying produced signatures in tests outside `fava-signer-local`**: Rejected on 2026-10-26 (`48301/transcript^522`).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-primitives/src/` and are covered by unit tests (`crates/fava-primitives/src/tests.rs`), **not** by BDD, because they were proposed or extrapolated by agents rather than explicitly specified by Pablo:

1. **Exact set of 6 `KIND_*` constants, specifically `KIND_COMMENT = 1111` (`docs/specs/primitives.md` A21)**:
   - *Current code*: Exports `KIND_METADATA` (0), `KIND_TEXT_NOTE` (1), `KIND_CONTACT_LIST` (3), `KIND_EVENT_DELETION` (5), `KIND_COMMENT` (1111), and `KIND_RELAY_LIST` (10002).
   - *Provenance*: Pablo wrote `const KIND_TEXT_NOTE = 1` as an example on 2026-11-04; an agent chose the six constants. Unlike kinds 0/1/3/5/10002, `KIND_COMMENT` (1111) is a NIP-22 protocol kind used by `fava-event-builder`'s reply helper.
   - *Open question for Pablo*: Should `KIND_COMMENT` stay in `fava-primitives` or move to a protocol/reply crate to keep `fava-primitives` free of protocol-specific kind constants?
2. **Name `FilterSnapshot` (`docs/specs/primitives.md` A20)**:
   - *Current code*: Renamed from `Filter` to `FilterSnapshot` on 2026-11-02 (`48994/transcript^665`) so app-facing reactive `Filter` takes the name `Filter`.
   - *Provenance*: Pablo questioned the name on 2026-11-03 (`48999/transcript^224`: *"why do we need this FilterSnapshot thing at all?"*) and said `"go"` (`^313`) when told it stays unexported from `fava`; still marked open in A20.
3. **Empty `ids`, `kinds`, and tag sets & `FilterSnapshot::matches_nothing()` (`docs/specs/primitives.md` A19)**:
   - *Current code*: `FilterSnapshot::matches_nothing()` returns `true` when any of `ids`, `authors`, `kinds`, or a `generic_tags` entry is present and empty; `matches_filter` returns `false` for all of them.
   - *Provenance*: Empty `authors` matching nothing follows Pablo's 2026-09-06 no-selected-account agreement (`docs/EXPLICIT_REQUIREMENTS.md` L611–613, covered in BDD via `matches_filter` / `PreparedEvent::matches`); generalizing the same rule to `ids: []`, `kinds: []`, and the `matches_nothing()` helper itself were proposed by an agent in A19 and are excluded from BDD.
4. **Unknown / custom keys in filters (`48994/transcript^1598`, `^1659`)**:
   - *Current code*: `FilterSnapshot` supports only NIP-01 standard fields plus `#<single-ascii-letter>` tags.
   - *Provenance*: On 2026-11-02 Pablo asked whether an app can pass custom keys like `{ some_made_up_filter: "..." }` and deferred it: *"re: unknown keys in filters: ok, that's fine; jot down as something to revisit in the future because we will need it."*
5. **Kind 41 not replaceable (`docs/specs/primitives.md` A8)**:
   - *Current code*: `is_replaceable(41)` returns `false` (agent-chosen deviation from external `nostr` 0.45.3).
6. **Colon-containing `Coordinate` identifiers (`docs/specs/primitives.md` A7)**:
   - *Current code*: `Coordinate::from_str` uses `splitn(3, ':')`, allowing colons inside the `d` identifier (agent-chosen deviation from `nostr` 0.45.3).
7. **`RelayUrl` trailing-slash spelling preservation and multiple `://` rejection (`docs/specs/primitives.md` A10, A18)**:
   - *Current code*: `RelayUrl::as_str()` keeps a trailing slash only if the parsed input ended with one, while equality/ordering/hashing use the normalized `url::Url`; URLs with more than one `://` fail parsing. Both are agent-chosen details.
8. **`Tag::hashtag` lowercasing, empty tag array rejection, and empty-value `d` tag (`docs/specs/primitives.md` A11)**:
   - *Current code*: `Tag::hashtag` lowercases its input; `Tag::parse([])` returns `ParseError`; `identifier()` returns `None` if the first `d` tag has no second element. Agent-chosen details.
9. **`Decrypted` placement (`docs/specs/primitives.md` A23)**:
   - *Current code*: `Decrypted { pub event: Event, pub plaintext: String }` lives in `fava-primitives` so `fava` and `fava-nip51` can share it without adding a signer dependency to `fava-nip51`.
10. **`Event::verify` BIP-340 test vectors (`docs/specs/primitives.md` A17)**:
    - *Current code*: No synthetic BIP-340 signature vectors in `fava-primitives`; produced-signature verification tests live solely in `fava-signer-local` per `48301/transcript^522`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-009`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-primitives/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unit-test edge cases, or out-of-crate responsibilities (such as Bech32/NIP-19, `EventBuilder`, signing, or protocol-specific kinds).
- **SC-003**: `fava-primitives` retains zero dependency on the external `nostr` crate, `bech32`, or any other `fava-*` crate (except optional `fava-uniffi` behind the `uniffi` feature), has no `Kind` newtype, and uses no `"secret"` naming.
- **SC-004**: `cargo test -p fava-primitives --test bdd` passes cleanly with all scenarios and steps passing, and `crates/fava-primitives/BUILD.bazel` defines the matching `rust_test(name = "bdd", ...)` target.
