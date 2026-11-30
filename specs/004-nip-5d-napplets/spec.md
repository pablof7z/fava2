# Feature Specification: NIP-5D Read-Only Manifest Resolution

- **Feature Branch**: `nip-5d-napplets`
- **Created**: 2026-11-30
- **Status**: Draft
- **Spec Reference**: NIP-5D draft (`nostr-protocol/nips#2303`, commit `15b70445009c0eda10e71afea9426d4d21c77577`, updated `2026-11-30`)
- **Assessment Input**: [Decision](../../.specify/assessments/nip-5d-napplets/decision.md) (Verdict: `go`, Option A — Read-only NIP-5D manifest resolution)

## Problem & Goal

Host applications built on `fava2` that want to act as NIP-5D napplet shells — starting with Opensidian and open to any future shell — need a reusable, host-agnostic way to resolve and decode NIP-5D napplet manifest events (kinds `5129`, `15129`, and `35129`) without hand-rolling NIP-5D protocol code in application code, adopting a competing Nostr stack, or leaking NIP-5D concepts into `fava`.

This feature covers **Option A**: host-side, read-only NIP-5D manifest resolution and decoding in Rust. Blossom artifact downloading and verification, host webview sandboxing and CSP, NAP capability brokering, manifest publishing, NIP-5A (`nsites`), `eskema/nostrapps` (`napps`), NIP-89 shell handler advertisements, and Swift/UniFFI bindings are outside scope.

## User Scenarios & Testing

### User Story 1 — Decode a NIP-5D Manifest Event (Priority: P1)

A host application receives a Nostr event of kind `5129` (pinned snapshot), `15129` (replaceable root napplet), or `35129` (addressable named napplet) and decodes its NIP-5D manifest metadata so the host knows which artifact hash to fetch, which Blossom servers are hinted, which NAP capabilities are required or optional, what archetypes and intents are advertised, and what presentation/source/lineage metadata is attached.

**Why this priority**: Pure manifest decoding is the foundational protocol contract. Every live resolution, cache read, and host compatibility check builds on it.

**Independent Test**: Construct synthetic and canonical NIP-5D manifest events for kinds `5129`, `15129`, and `35129` (plus malformed and unknown-tag cases) and verify exact decoded fields, hard rejections, and permissive ignore behavior without any network or relay runtime.

**Acceptance Scenarios**:

1. **Given** a valid kind `35129` named manifest carrying `d`, `x`, `z`, `i`, `R`, `O`, `icon`, `screenshot`, `preview`, `server`, `title`, `source`, `source-commit`, `source-archive`, and plain-text `content`, **When** the host decodes the event, **Then** every structured field is extracted faithfully and all original tags are preserved in order.
2. **Given** a valid kind `5129` snapshot manifest carrying `x`, `a`, and `A` lineage tags and no `d` tag, **When** the host decodes the event, **Then** the snapshot kind, artifact hash, parent coordinate, and root coordinate are decoded.
3. **Given** a valid kind `15129` root manifest carrying `x` and no `d` tag, **When** the host decodes the event, **Then** the root kind and artifact hash are decoded with no `d` identifier.
4. **Given** an event that is not kind `5129`, `15129`, or `35129`, or lacks a valid single 64-character lowercase-hex `x` tag, or carries multiple `x` tags, or breaks the kind-specific `d` tag rule (`35129` missing/empty/repeated `d`; `5129`/`15129` carrying any `d`), **When** the host decodes the event, **Then** decoding rejects the event with a clear parse error.
5. **Given** a valid manifest event carrying malformed or repeated optional tags (`icon` with SVG or bad hash, broken `screenshot` entries alongside valid ones, multiple `preview` tags, invalid `source` or orphan `source-commit`, invalid `source-archive`, invalid `a`/`A`, or unknown future draft tags), **When** the host decodes the event, **Then** decoding still succeeds, ignores only the invalid optional entries/fields, preserves valid entries in order, and keeps all original tags intact.

---

### User Story 2 — Resolve a Live Manifest by Reference with Routing or Relay Hints (Priority: P1)

A host application holds a typed napplet reference — a snapshot event ID (`5129`), a root author public key (`15129`), or a named publisher + identifier coordinate (`35129`) — and resolves its manifest live through `fava` using installed routers, optional additive relay hints (such as those decoded from NIP-19 `nevent`/`naddr` by `fava-nip19`), or explicit relay selection.

**Why this priority**: Resolving live manifests from relays and local cache — including tracking updates to replaceable/addressable manifests and retractions on deletion — is the core capability a shell needs before loading an applet artifact.

**Independent Test**: Against an in-memory relay transport and `fava`, resolve each of the three reference forms (`5129`, `15129`, `35129`), supply additive relay hints for a snapshot, push a newer version of a replaceable/addressable manifest, push a NIP-09 deletion, and drop the subscription handle to verify relay `CLOSE`.

**Acceptance Scenarios**:

1. **Given** a `5129` snapshot reference and a relay holding the snapshot event, **When** the host resolves the reference (optionally chaining additive relay hints or exclusive relays), **Then** the live query emits the decoded snapshot manifest.
2. **Given** a `15129` root reference or `35129` named reference, **When** the author later publishes a newer valid manifest event for that coordinate, **Then** the live query updates to the newer manifest without host-side version tracking.
3. **Given** an active manifest resolution, **When** a valid NIP-09 deletion event removes the manifest event (or a newer invalid replaceable/addressable event supersedes it), **Then** the live query retracts the removed manifest rather than serving stale data.
4. **Given** a resolved manifest subscription, **When** the caller drops the started subscription and all live handles derived from it, **Then** the underlying relay request closes through `fava`'s normal subscription lifecycle.
5. **Given** a napplet reference, **When** the caller builds its filter for a one-shot local cache query through `fava`, **Then** any already-cached matching manifest event is returned immediately without opening a relay request.

---

### User Story 3 — Check Capability Compatibility Against Shell Policy (Priority: P2)

A host shell has a known set of NAP capability domains it can expose (for example `["relay", "theme"]`). Before fetching or launching an applet, the host checks a decoded manifest's declared `R` (required) domains against its available domains to decide whether to load, warn, or refuse.

**Why this priority**: NIP-5D explicitly requires shells to inspect the complete local `R` set (`event requirements ⊆ runtime capabilities`) rather than trusting relay filters or treating `O` domains as mandatory.

**Independent Test**: Evaluate manifests with zero, subset, exact-match, and missing `R` domains (alongside absent `O` domains and unknown/unregistered domain strings) against shell capability sets.

**Acceptance Scenarios**:

1. **Given** a manifest with `R` tags `["relay", "storage"]` and `O` tag `["theme"]`, **When** a shell offers `["relay", "storage"]`, **Then** the manifest is reported as supported with no missing required capabilities (missing `O` does not block).
2. **Given** a manifest with `R` tags `["relay", "storage"]`, **When** a shell offers only `["relay"]`, **Then** missing required capabilities returns `["storage"]` and support checks return `false`.
3. **Given** a manifest with no `R` tags, **When** checked against any shell capability set (including empty), **Then** it is reported as supported with no missing required capabilities.
4. **Given** a manifest declaring a novel/unregistered NAP domain in `R` (for example `"calendar-sync"`), **When** decoded and checked, **Then** decoding preserves the domain name without rejecting it against a hardcoded allowlist, and compatibility checks report it as missing unless the shell explicitly provides `"calendar-sync"`.

---

### User Story 4 — Discover Manifests by Authors (Priority: P3)

A host application wants to discover all valid napplet manifests (`5129`, `15129`, and `35129`) published by one or more authors — including dynamic author sets such as the logged-in user's follows from `fava-follows`.

**Why this priority**: Composing manifest discovery with `fava`'s reactive `Values<PublicKey>` inputs (such as `fava.follows(...)`) proves protocol composition without adding any special-case discovery machinery.

**Independent Test**: Publish valid manifests of kinds `5129`, `15129`, and `35129` alongside non-manifest events and malformed manifests under different authors; verify the author discovery query returns only valid manifests for the selected authors and reacts when the author set changes.

**Acceptance Scenarios**:

1. **Given** static or live author keys, **When** the host queries manifests by those authors, **Then** valid `5129`, `15129`, and `35129` manifests from those authors are returned, while non-manifest kinds and invalid manifests are skipped.
2. **Given** an empty author set, **When** the host starts the discovery query, **Then** no relay request is emitted and the result set stays empty until authors are added.

---

### Edge Cases

- **Uppercase hex in `x`, `icon`, `screenshot`, `preview`, `source-commit`, or `source-archive`**: Rejected for `x` (per NIP-5D's lowercase-hex requirement); ignored for optional fields (`icon`, `screenshot`, `preview`, `source-commit`, `source-archive`).
- **Multiple `x` tags**: Even if identical, a manifest with more than one `x` tag MUST be rejected.
- **Empty `content`**: Under `fava2`'s under-validation rule, an event with empty `content` still decodes with `description == ""` rather than failing playback, while non-empty `content` is preserved verbatim as plain text.
- **Duplicate capability/archetype/server tags**: Deduplicated while preserving first-seen order.
- **Invalid `i` (intent) tags**: Missing identity, empty identity, identity containing `?` or ASCII whitespace, or empty/whitespace parameter names are ignored without rejecting the manifest.
- **NIP-92 `key value` parsing in `screenshot` and `preview`**:
  - Fields split on the first ASCII space so `alt` text may contain spaces (e.g., `"alt The puzzle board"` -> key `"alt"`, value `"The puzzle board"`).
  - Tag order is preserved for `screenshot`; an unusable `screenshot` tag is dropped without affecting other `screenshot` tags.
  - Multiple `preview` tags cause `preview` to be `None` (even if one is malformed).
  - Repeated optional fields inside one media tag (e.g., two `m` fields or two `dim` fields) cause that optional field to be ignored while the rest of the media entry survives.
  - Repeated `x` fields inside one media tag cause that media tag to be ignored.
  - `duration` is decoded only for `preview` (non-negative finite seconds); ignored on `screenshot` or when negative/malformed.
- **`source-commit` without valid `source`**: Ignored (`None`), even if the commit hex itself is valid 40-char or 64-char lowercase hex.
- **Lineage `a`/`A` tags on `15129` or `35129`, or pointing to non-napplet kinds**: Ignored (`None`); never blocks decoding or verification.
- **Coordinate conversion**: Converting a `Coordinate` with kind `35129` and empty `d` tag, or kind `15129` with non-empty `d` tag, or any non-napplet kind fails with a parse error.
- **No duplicate verification**: The decoder never checks event signatures, event ID hashes, or NIP-40 expiration (`fava-events` owns those checks at ingest).

## Requirements

### Functional Requirements

- **FR-001**: Provide NIP-5D manifest kind constants (`5129` snapshot, `15129` root, `35129` named) owned exclusively by the new protocol crate, without adding NIP-5D awareness to `fava` or `fava-primitives`.
- **FR-002**: Decode any `fava-primitives` `Event` into a typed manifest structure covering event metadata (`id`, `pubkey`, `created_at`, `kind`), identifier (`d`), artifact SHA-256 hash (`x`), plain-text description (`content`), optional `title`, required (`R`) and optional (`O`) NAP capabilities, archetypes (`z`), advertised intents (`i`), Blossom `server` hints, optional content-addressed `icon`, ordered `screenshot` entries, optional `preview`, optional `source` / `source-commit` / `source-archive`, snapshot lineage (`a` / `A`), and all original raw `tags`.
- **FR-003**: Reject decoding when the event kind is not `5129`, `15129`, or `35129`; when `x` does not occur exactly once with a 64-character lowercase-hex SHA-256; when kind `35129` does not carry exactly one non-empty `d` tag; or when kind `5129` or `15129` carries any `d` tag.
- **FR-004**: Ignore malformed, unsupported, or cardinality-violating optional tags (`icon`, `screenshot`, `preview`, `source`, `source-commit`, `source-archive`, `i`, `a`, `A`) per NIP-5D's ignore rules without rejecting an otherwise valid manifest, and never reject unknown tags.
- **FR-005**: Never hardcode an allowlist of NAP capability names (`R`/`O`), archetypes (`z`), or intent registries (`i`), and never drop declared non-empty `R` capabilities during decoding.
- **FR-006**: Represent napplet references internally with typed `fava-primitives` values (`EventId`, `PublicKey`, `Coordinate`), never raw Bech32 strings (Bech32 remains exclusively `fava-nip19`'s boundary).
- **FR-007**: Construct standard `fava` `Filter` values for any single napplet reference and for all NIP-5D manifest kinds so callers can reuse `fava`'s native `query`, `subscribe`, and relay-scoping operations.
- **FR-008**: Provide live manifest resolution by napplet reference and live manifest discovery by reactive author sets (`Values<PublicKey>`) composed directly over `fava`'s `LiveQuery`, supporting installed routers, additive relay hints (`on_relays`), exclusive relays (`only_on_relays`), cache-only reads (`use_relays(false)`), replacement updates, NIP-09 deletion retraction, and automatic teardown on drop.
- **FR-009**: Provide local required-capability compatibility checks on decoded manifests (`missing_capabilities` / `is_supported_by`) enforcing `required_capabilities ⊆ available_capabilities` while never blocking on missing `optional_capabilities`.
- **FR-010**: Remain completely independent of Blossom HTTP fetching, blob caching, host webview/sandbox runtimes, NAP message brokering, manifest publishing, and Opensidian-specific concepts.

### Key Entities

- **`NappletKind`**: Manifest kind (`Snapshot` = `5129`, `Root` = `15129`, `Named` = `35129`).
- **`NappletRef`**: Typed reference to one napplet manifest (`Snapshot(EventId)`, `Root(PublicKey)`, `Named { author: PublicKey, identifier: String }`).
- **`NappletManifest`**: Decoded NIP-5D manifest carrying event metadata, identity (`d` + `x`), descriptive metadata, capabilities, archetypes, intents, Blossom server hints, icon, presentation media, source metadata, lineage, and raw tags.
- **`NappletIntent`**: Queryless intent identity and its advertised parameter names.
- **`NappletIcon`**: Content-addressed icon declaration (`sha256`, `mime_type` restricted to PNG/JPEG/WebP).
- **`NappletMedia`** & **`NappletDimensions`**: Content-addressed screenshot or preview declaration (`sha256`, optional `mime_type`, `dimensions`, `size`, `duration`, `alt`).
- **`NappletSourceArchive`**: Independently downloadable HTTPS source archive declaration (`url`, `sha256`, `mime_type`).

## Success Criteria

- **SC-001**: All three NIP-5D manifest kinds (`5129`, `15129`, `35129`) decode accurately against canonical NIP-5D (`nostr-protocol/nips#2303`, `15b70445009c0eda10e71afea9426d4d21c77577`) examples and edge cases with 100% pass rate in unit, integration, and doc tests under both Bazel (`tools/bazelw test`) and Cargo (`cargo test`).
- **SC-002**: Live resolution reacts to replaceable (`15129`) and addressable (`35129`) updates, NIP-09 deletions, malformed replacements, additive relay hints (including `5129` snapshots), and subscription drop teardown without custom caching or polling.
- **SC-003**: `fava` and `fava-primitives` have zero dependencies on or references to NIP-5D or `fava-napplets`.
- **SC-004**: Any Rust host application (Opensidian or a non-Opensidian shell) can resolve a NIP-5D manifest and verify capability compatibility in under 10 lines of public API calls with zero Opensidian-specific concepts and zero hand-rolled NIP-5D tag parsing.
- **SC-005**: Workspace build (`tools/bazelw build //...`) and `fava-napplets` test + doctest suites pass cleanly with zero warnings.
- **SC-006**: Canonical repository documentation (`docs/specs/napplets.md`, `docs/specs/README.md`, `docs/specs/boundaries.md`, `docs/specs/protocols.md`, `crates/fava-napplets/README.md`) accurately reflects the new crate's ownership, boundaries, and design assumptions.
