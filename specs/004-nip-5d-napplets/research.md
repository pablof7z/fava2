# Research & Design Decisions: NIP-5D Read-Only Manifest Resolution

## 1. Pinned NIP-5D Draft Specification

- **Source**: `nostr-protocol/nips#2303` ("NIP-5D: nostr web applets", `draft` `optional`, file `5D.md`).
- **Pinned commit SHA**: `15b70445009c0eda10e71afea9426d4d21c77577` (updated `2026-11-30T09:12:11Z`).
- **Cross-checked reference implementations**:
  - `kehto/web` (`packages/nip/src/5d/current-manifest.ts`, `presentation-media.ts`, `source-metadata.ts`)
  - `napplet/web` (`packages/conformance/src/validators/manifest.ts`)
- **Summary of wire contract**:
  - Manifest event kinds: `5129` (regular snapshot, no `d` tag), `15129` (replaceable root, no `d` tag), `35129` (addressable named, exactly one `d` tag).
  - Required artifact content address: exactly one `x` tag containing the 64-character lowercase-hex SHA-256 of `/index.html`.
  - Plain-text description in `event.content`; optional display label in `title`.
  - Capabilities: repeated `R` (required bare NAP domain) and `O` (optional bare NAP domain) tags; declarations only, never grants; indexable via NIP-01 `#R` / `#O`.
  - Routing hints: repeated `z` (archetype) and `i` (queryless intent + 0+ parameter names) tags; external registries.
  - Blossom hints: repeated `server` tags.
  - Content-addressed icon: `0-1` `icon` tag (`["icon", "<sha256>", "<mime>"]`, MIME restricted to `image/png`, `image/jpeg`, `image/webp`; invalid/repeated ignored).
  - Presentation media: `0+` `screenshot` tags and `0-1` `preview` tag using NIP-92 `key value` fields split at the first ASCII space; exactly one lowercase-hex `x` required per entry; optional `m`, `dim`, `size`, `alt`, plus `duration` on `preview`; repeated `preview` tags ignored; unusable entries ignored without suppressing usable ones.
  - Source metadata: `0-1` `source` (HTTP/HTTPS/SSH/Git/Nostr URL or Git scp-like `[user@]host:path`; no `file:` or local paths), `0-1` `source-commit` (40 or 64 lowercase hex; ignored without valid `source`), `0-1` `source-archive` (4 elements: HTTPS URL without userinfo/fragment, 64 lowercase hex, MIME type); malformed or repeated ignored.
  - Snapshot lineage (`5129` only): `0-1` `a` (parent coordinate) and `0-1` `A` (root coordinate) pointing to `15129` or `35129` napplet addresses; provenance only.

## 2. Crate Boundary & Naming (`fava-napplets`)

- **Decision**: Create `crates/fava-napplets` (Rust crate `fava_napplets`), Rust-only (no `uniffi` feature in Option A).
- **Rationale**: `docs/specs/protocols.md` and `docs/specs/boundaries.md` establish the standing user rule: *"NIP document numbering does not define crate boundaries."* Domain protocol crates are named for their concept (`fava-follows`, `fava-profile`, `fava-simple-groups`, `fava-feed`), while only pure encoding/structural primitives carry NIP numbers (`fava-nip19`, `fava-nip49`, `fava-nip51`). `fava` and `fava-primitives` remain completely unaware of NIP-5D.
- **Alternatives considered**: Naming the crate `fava-nip5d` (rejected per concept-naming rule); placing manifest parsing inside `fava` (rejected per Constitution Principle II — One Owner per Concern).

## 3. Under-Validation vs. NIP-5D Hard Rejection Rules

- **Decision**: Enforce only NIP-5D's hard structural/identity rules and follow NIP-5D's ignore rules plus `fava2`'s under-validation principle everywhere else:
  - **Hard reject (`Err(ParseError)`)**:
    1. Event kind is not `5129`, `15129`, or `35129`.
    2. `x` tag count != 1, or its value is not a 64-character lowercase ASCII hex string.
    3. For kind `35129`: `d` tag count != 1 or value is empty.
    4. For kinds `5129` and `15129`: any `d` tag is present.
  - **Permissive / ignore (never rejects manifest)**:
    - `content`: preserved verbatim as `description` (even if empty, honoring `fava2`'s under-validation rule rather than blocking playback on an author omitting a description; callers can check `description.is_empty()`).
    - `title`: first non-empty `title` tag value.
    - `R` / `O`: every non-empty value preserved in order (deduplicated) without a hardcoded NAP domain allowlist or overly strict regex — guarantees unknown future NAP names are never silently dropped from `R`, keeping local capability checks fail-safe.
    - `z`: every non-empty value preserved in order (deduplicated) without an archetype allowlist.
    - `i`: keep tags with a non-empty queryless identity (no `?`, no ASCII whitespace) and non-empty whitespace-free parameter names; skip malformed `i` tags without cross-filtering against `z`.
    - `server`: keep every non-empty value in order (deduplicated) as raw strings (HTTP Blossom origins, not `RelayUrl`).
    - `icon`, `screenshot`, `preview`, `source`, `source-commit`, `source-archive`, `a`, `A`: follow NIP-5D's explicit ignore rules for malformed, unsupported, or repeated tags.
    - Unknown tags: ignored during structured extraction and preserved verbatim in `manifest.tags`.
- **Rationale**: Balances NIP-5D's security rule (*"a manifest that does not carry exactly one `x` tag MUST be rejected"*) with `fava2`'s *"rather under validate than over validate"* rule and forward compatibility with an unmerged draft.

## 4. Error Type Reuse (`fava_primitives::ParseError`)

- **Decision**: Return `Result<NappletManifest, ParseError>` from `NappletManifest::from_event(&Event)` and `Result<..., ParseError>` from `NappletRef::named` / `TryFrom<Coordinate>` / `TryFrom<u16>`.
- **Rationale**: `docs/specs/protocols.md` explicitly records the user rejecting per-event-type error boilerplate (such as `ContactListError` or `GroupMetadataError`). `fava-simple-groups` already reuses `fava_primitives::ParseError`. Additionally, Rust's `Result<T, E>` implements `IntoIterator<Item = T>`, so `NappletManifest::from_event` passes directly into `SubscribeBuilder::flat_map(NappletManifest::from_event)` with zero `.ok()` adapter while still giving direct callers an informative error message.

## 5. Live Resolution, Relay Hints, and Lifecycle

- **Decision**: Expose `pub trait FavaNapplets` implemented for `fava::Fava` with:
  - `fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>`
  - `fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>`
  and `NappletRef::filter(&self) -> Filter` + `manifest_filter() -> Filter`.
- **Rationale**:
  - `NappletRef::Snapshot(EventId)` has no author in its filter, so outbox routing cannot discover relays on its own; callers routinely hold relay hints (e.g., decoded from NIP-19 `nevent` or `naddr` via `fava-nip19`) and need `.on_relays(hints)` or `.only_on_relays(relays)`.
  - Returning `LiveQuery<NappletManifest>` (matching `fava-follows`'s `fava.follows(authors) -> LiveQuery<PublicKey>`) gives callers **one** composable door that supports default routing, `.on_relays(hints)`, `.only_on_relays(relays)`, `.use_relays(false)`, `.skip_cache()`, `.sorted(By::Newest)`, `.start()`, and `ValueSubscription::requests()` (for EOSE and relay failure visibility) without inventing a custom builder or handle type.
  - Replacement of `15129` (replaceable) and `35129` (addressable) events, NIP-09 deletion retractions, and signature verification are already handled by `fava-events` and `fava-observations`. When a newer event replaces a previous one, `fava_observations::mapped` atomically swaps the set entry (or empties it if deleted or superseded by a malformed event).
  - Dropping the started `ValueSubscription` and any cloned `Live` handles automatically closes the underlying relay `REQ`.
- **Alternatives considered**:
  - Returning an immediately started `Live<Option<NappletManifest>>` (like `fava.profile`): prevents callers from chaining `.on_relays(hints)` for `5129` snapshots or inspecting relay request progress/errors.
  - Embedding relay hints inside `NappletRef`: rejected because `docs/specs/boundaries.md` and `docs/specs/protocols.md` rule against wrapper relay-list types when relays are not part of the entity's identity (unlike NIP-29 groups where a group ID only exists on its host relays).

## 6. `Ord`-Clean Field Representation

- **Decision**: Represent `preview` duration as `Option<std::time::Duration>` (parsed cleanly from non-negative finite decimal seconds into seconds + nanoseconds) and SHA-256 digests as validated lowercase-hex `String`.
- **Rationale**:
  - `LiveQuery<V>` requires `V: Ord + Clone + Send + Sync + 'static`. `f64` does not implement `Ord` or `Eq`; `std::time::Duration` is idiomatic Rust, exact, and derives `PartialEq, Eq, PartialOrd, Ord, Hash`.
  - Validated `String` for SHA-256 digests avoids inventing a `fava-napplets`-private hash wrapper that could later clash with `blossom-support`, while integrating directly with Blossom URLs and string comparisons.

## 7. Dependencies & Non-Overlap with Blossom

- **Decision**: Normal dependencies of `fava-napplets` are only `fava`, `fava-primitives`, and `url` (all already in workspace `Cargo.toml`). No `reqwest`, no HTTP client, no `sha2` blob hashing, no `fava-nip19` dependency.
- **Rationale**: Blossom HTTP downloads, server fallback, blob caching, and artifact SHA-256 verification belong to the separate `blossom-support` track. Bech32 decoding (`nevent`/`naddr`/`npub`/`nprofile`) belongs to `fava-nip19`; callers decode Bech32 at their UI/input edge into `EventId`/`PublicKey`/`Coordinate` and pass typed values plus parsed `RelayUrl` hints into `fava-napplets`.
