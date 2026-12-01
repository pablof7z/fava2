# Feature Specification: `fava-napplets`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Related Feature Spec**: [`specs/004-nip-5d-napplets/spec.md`](../../004-nip-5d-napplets/spec.md) *(initial Option A feature specification; see Gaps & Divergences below for differences from the current crate implementation)*

**Input**: User-authored requirements for `fava-napplets`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` session `49306/transcript` in `fava-new` and `01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript` in Opensidian, plus governing cross-crate rulings from `docs/specs/product.md`, `docs/specs/boundaries.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent design assumptions (`docs/specs/napplets.md` A1–A9) or unapproved validations are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-napplets` provides host-agnostic, read-only NIP-5D napplet manifest decoding, local capability compatibility checking, and live resolution over `fava` for kinds `5129` (pinned snapshots), `15129` (replaceable roots), and `35129` (addressable named applets).

- **Owns**:
  - NIP-5D manifest kinds (`5129`, `15129`, `35129`) and typed manifest references (`NappletRef`) expressed in `fava-primitives` types (`EventId`, `PublicKey`, `Coordinate`).
  - Pure, permissive manifest decoding (`NappletManifest::from_event`) extracting artifact SHA-256 hash (`x`), identifier (`d` on `35129`), plain-text description (`content`), capability declarations (`R`/`O`), archetypes (`z`), intents (`i`), Blossom `server` origin hints, presentation/source/lineage metadata, and all original raw `tags`.
  - Local required-capability compatibility evaluation (`is_supported_by`, `missing_capabilities`, `exposed_capabilities`) against any shell's available capability set without hardcoded capability allowlists.
  - Composable live resolution and author discovery over `fava::LiveQuery` (`FavaNapplets`) supporting additive relay hints (`.on_relays(...)`), replaceable/addressable updates, NIP-09 deletion retraction, subscription drop teardown, and offline/cache reads.
- **Does NOT own**:
  - Blossom HTTP fetching, server-list discovery, blob caching, or artifact SHA-256 verification (owned separately by `fava-blossom`).
  - Host UI, editor integration, iframe/webview sandboxing, `srcdoc` CSP, or Opensidian-specific concepts (owned by host shells such as Opensidian).
  - Shell-side NAP capability brokering or runtime permission prompts.
  - Manifest authoring or publishing (Option A is read-only for now).
  - Event signature/ID verification, storage, relay transport, replacement resolution, or NIP-09 deletion mechanics (`fava-events`, `fava-observations`, and `fava` own those).
  - Bech32 decoding (`nevent`/`naddr` belong to `fava-nip19` at the user-facing edge).
  - `fava-repl` commands/showcases (owned by `fava-repl`).
  - Any NIP-5D awareness inside `fava` or `fava-primitives`.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-28 15:33 | Claude `e818c1a1-a463-4012-8173-16fb56289f5a` (`docs/specs/product.md` L49) | `nmp` | Design for all apps, never a single consumer ("prioritize around what's RIGHT for all apps; not a fucking SINGLE app"). |
| 2026-07-28 20:16 | Claude `e818c1a1-a463-4012-8173-16fb56289f5a` (`docs/specs/product.md` L69–71) | `nmp` | Core knows no protocol; protocol crate owns its protocol; Bech32 (`npub`/etc.) is outward-facing only while internal APIs use typed primitives. |
| 2026-08-24 13:37–13:38 | Pi `01a03010-045c-7aeb-b3c1-9c0876893281` (`docs/specs/boundaries.md` L93–97) | `fava-old` | Protocol crates compose simply on primitives, decode only their protocol, and never repeat signature/hash/tag-count checks. |
| 2026-09-02 05:12 & 2026-09-03 08:14 | Claude `034e23e7` & `6f0b5ae4` (`docs/specs/boundaries.md` L457–464) | `fava-new` | Under-validate rather than over-validate; malformed optional tags must not break otherwise usable events. |
| 2026-11-30 09:26 | `digdig` `49306/transcript^0` (`docs/EXPLICIT_REQUIREMENTS.md` L3708) | `fava-new` | Requested NIP-5D napplets support in `fava2`, noting Opensidian as the first consumer and pointing to `01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript` for host context. |
| 2026-11-30 | `digdig` `49306/transcript^22`, `^26`, `^31` (`docs/EXPLICIT_REQUIREMENTS.md` L3715–3717) | `fava-new` | Selected **Option A** (read-only NIP-5D manifest resolution) for now, directed autonomous build + testing + merge, and noted Blossom support is underway separately. |
| 2026-11-30 | `digdig` `01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript^546`, `^754`, `^910` | `opensidian` | Confirmed `fava2` is gaining basic napplet and Blossom support separately, which Opensidian consumes to run real napplets from Nostr. |
| 2026-11-30 | `digdig` `49306/transcript^76` | `fava-new` | Requested well-thought-out `fava-repl` commands/showcases for napplets (owned by `fava-repl`, not `fava-napplets`). |
| 2026-11-30 | `digdig` `49306/transcript^81`, `^83` | `fava-new` | Removed PR number reference to the NIPs repository from `crates/fava-napplets/README.md`; refer to NIP-5D directly. |
| 2026-11-30 | `digdig` `49306/transcript^85` | `fava-new` | Asked agents to review comparable libraries (Applesauce, Amethyst) for idiomatic Rust/`fava` DSL and API patterns for `fava-napplets`. |
| 2026-11-30 | `digdig` `49306/transcript^118`, `^126` | `fava-new` | Asked how shell capabilities work and whether a standalone napplet shell could be built on `fava`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in Pablo's verified requests (read-only NIP-5D manifest resolution under Option A, general-purpose host support, permissive decoding, and separation from Blossom) are encoded in the executable BDD suite (`crates/fava-napplets/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Decode NIP-5D manifests (kinds `5129`, `15129`, `35129`) permissively (Priority: P1)

A host application decodes NIP-5D manifest events for pinned snapshots (`5129`), replaceable roots (`15129`), and addressable named applets (`35129`) to obtain the artifact SHA-256 hash, Blossom server hints, capability declarations, archetypes, intents, presentation/source/lineage metadata, and all original tags, while rejecting events that violate core manifest identity rules and tolerating unknown or malformed optional tags.

**Why this priority**: Decoding NIP-5D manifest events is the foundational contract of Option A that every host shell and live query builds on.

**Independent Test**: Construct synthetic NIP-5D events for kinds `5129`, `15129`, `35129`, structurally invalid events, and manifests carrying unknown or malformed optional tags, then decode them with `NappletManifest::from_event` without any relay runtime.

**Acceptance Scenarios** (`crates/fava-napplets/tests/features/manifest_decoding.feature`):

1. **Given** a kind `35129` named manifest event with `d`, `x`, `title`, `z`, `i`, `R`, `O`, `server`, `icon`, `screenshot`, `preview`, `source`, `source-commit`, `source-archive`, and plain-text `content`, **When** decoded via `NappletManifest::from_event`, **Then** all structured fields are extracted faithfully (including Blossom server hints ready to pass to a separate Blossom fetcher) and all original tags remain preserved in `tags`. *(Maps to `FR-001`, `FR-002`, `FR-005`)*
2. **Given** a kind `15129` root manifest event carrying `x` and no `d` tag, **When** decoded, **Then** its kind is `Root`, its `artifact_hash` matches `x`, and its `identifier` is absent. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a kind `5129` snapshot manifest event carrying `x`, parent `a`, root `A`, and no `d` tag, **When** decoded, **Then** its kind is `Snapshot`, its `artifact_hash` matches `x`, and both `parent` and `root` coordinates are decoded. *(Maps to `FR-001`, `FR-002`)*
4. **Given** events that break core NIP-5D structural rules (a non-manifest kind `1`, missing `x`, non-hex `x`, `35129` without `d`, `15129` with `d`, and `5129` with `d`), **When** each is decoded via `NappletManifest::from_event`, **Then** decoding rejects every invalid event with a parse error. *(Maps to `FR-001`)*
5. **Given** a valid kind `35129` manifest with empty `content`, malformed optional tags (an SVG `icon`, an unusable `screenshot`, an invalid `source`), and an unknown future tag `["x-future", "draft-v2"]`, **When** decoded, **Then** decoding succeeds with empty `description`, ignores the malformed optional tags, and retains `["x-future", "draft-v2"]` in `tags`. *(Maps to `FR-002`)*

---

### User Story 2 - Resolve NIP-5D manifests live with relay hints, updates, deletion, and cache reads (Priority: P1)

A host application holds a typed `NappletRef` (`Snapshot`, `Root`, or `Named`) or reactive author set and resolves manifests live through `fava` with additive relay hints, automatic replaceable/addressable updates, NIP-09 deletion and invalid-replacement retraction, clean subscription teardown on drop, and zero-REQ offline/cache reads.

**Why this priority**: Read-only live manifest resolution over `fava` (without duplicating storage, replacement, or deletion logic) is the core runtime value of Option A.

**Independent Test**: Run `fava` against `MockTransport` for kinds `5129`, `15129`, and `35129` using additive relay hints, out-of-order and newer replacements, NIP-09 deletions, malformed replacements, drop teardown, cache-only queries, and a reactive author `Value`.

**Acceptance Scenarios** (`crates/fava-napplets/tests/features/live_resolution.feature`):

1. **Given** a `5129` snapshot manifest stored on a hint relay with no default router installed, **When** the host resolves `NappletRef::snapshot(id)` with `.on_relays([hint_relay])`, **Then** the live query emits the decoded snapshot manifest and sends `CLOSE` to the hint relay when the subscription and live handle are dropped. *(Maps to `FR-003`)*
2. **Given** an active live query for a `15129` root reference on a routed relay, **When** version 2 arrives, followed by an older version 1, followed by a newer version 3, **Then** version 2 is emitted, older version 1 is ignored, and version 3 replaces version 2. *(Maps to `FR-003`)*
3. **Given** active live queries for two `35129` named references (`calendar` and `feed`) by the same author, **When** `calendar` is updated to v2 and then superseded by a malformed event lacking `x`, while `feed` receives a NIP-09 deletion, **Then** `calendar` updates independently of `feed`, `calendar` retracts to empty on the malformed replacement, and `feed` retracts to empty on the NIP-09 deletion. *(Maps to `FR-003`)*
4. **Given** a `35129` named manifest already present in the local event store, **When** resolved via `.use_relays(false)` and queried one-shot via `fava.query(reference.filter()).get()`, **Then** both return the manifest while opening zero relay requests. *(Maps to `FR-003`)*
5. **Given** a relay holding valid `5129`, `15129`, and `35129` manifests alongside an invalid manifest, a kind-`1` note, and another author's manifest, **When** the host subscribes with an empty reactive author set and later sets the author to Alice, **Then** zero relay requests open while empty, `napplets_by` returns Alice's valid living manifests (`15129` and `35129`), and `napplets(manifest_filter().authors(...))` returns all three valid manifest kinds while skipping invalid and unrelated events. *(Maps to `FR-003`)*

---

### User Story 3 - Check shell capability compatibility without hardcoded allowlists or Blossom coupling (Priority: P1)

A host shell checks whether a decoded manifest's required (`R`) NAP capabilities are satisfied by the capabilities the shell offers, without blocking on absent optional (`O`) capabilities and without restricting capability names to a hardcoded registry.

**Why this priority**: Checking required vs. optional capabilities locally is part of NIP-5D manifest resolution and lets any shell (Opensidian or another host) decide whether it can run an applet before invoking a separate Blossom fetcher.

**Independent Test**: Evaluate decoded manifests carrying required, optional, empty, and novel unregistered capability domains against shell capability sets via `is_supported_by`, `missing_capabilities`, and `exposed_capabilities`.

**Acceptance Scenarios** (`crates/fava-napplets/tests/features/capabilities.feature`):

1. **Given** a decoded manifest declaring required capabilities `["relay", "storage"]` and optional capability `["theme"]`, **When** checked against a shell offering `["relay", "storage"]`, **Then** `is_supported_by` is `true`, `missing_capabilities` is empty, and `exposed_capabilities` is `["relay", "storage"]`. *(Maps to `FR-004`)*
2. **Given** a decoded manifest declaring required capabilities `["relay", "storage"]`, **When** checked against a shell offering only `["relay"]`, **Then** `is_supported_by` is `false` and `missing_capabilities` is `["storage"]`. *(Maps to `FR-004`)*
3. **Given** a decoded manifest declaring no required capabilities, **When** checked against an empty shell capability set, **Then** `is_supported_by` is `true` and `missing_capabilities` is empty. *(Maps to `FR-004`)*
4. **Given** a decoded manifest declaring an unregistered required capability `"calendar-sync"` alongside a Blossom `server` hint, **When** checked against a shell offering `["relay"]` and then `["relay", "calendar-sync"]`, **Then** `"calendar-sync"` is preserved without allowlist rejection, reported as missing until provided, and supported once provided, while the manifest still surfaces its `artifact_hash` and Blossom `servers` hints independently of Blossom fetching. *(Maps to `FR-004`, `FR-005`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (NIP-5D manifest kinds and structural identity)**: `fava-napplets` MUST support NIP-5D manifest kinds `5129` (pinned snapshot), `15129` (replaceable root), and `35129` (addressable named applet) inside its own protocol crate (without adding NIP-5D awareness to `fava` or `fava-primitives`), rejecting events that break NIP-5D's manifest kind, `x` artifact SHA-256 hash, or kind-specific `d` tag rules.
  - Verbatim quotes:
    > "/speckit-assess-define I want to have support for napplets (Nip-5d) -- the first consumer would be opensidian -- look at `digdig read 01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript` for context"
    *(2026-11-30 09:26 UTC, `digdig` `49306/transcript^0`, `docs/EXPLICIT_REQUIREMENTS.md` L3708)*
    > "/speckit-assess-decide option A, or now. slug=nip-5d-napplets"
    *(2026-11-30, `digdig` `49306/transcript^22`, selecting Option A: read-only NIP-5D manifest resolution for kinds `5129`/`15129`/`35129`, `docs/EXPLICIT_REQUIREMENTS.md` L3715)*
    > "that OBVIOUSLY belongs in the nmp-nip29 crate! nmp doesn't know about ANY of this, but the nip29 crate does!"
    *(2026-07-28 20:16 UTC, Claude `e818c1a1`, `docs/specs/product.md` L71)*

- **FR-002 (Permissive manifest decoding without over-validation)**: `NappletManifest::from_event` MUST decode NIP-5D manifest metadata (`x`, `d`, `title`, `content`, `R`, `O`, `z`, `i`, `server`, `icon`, `screenshot`, `preview`, `source`/`source-commit`/`source-archive`, and `a`/`A` lineage on `5129`), preserve all original tags including unknown tags, accept empty `content`, ignore malformed optional tags without rejecting an otherwise valid manifest, and never duplicate `fava-events` signature/ID checks.
  - Verbatim quotes:
    > "Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always"
    *(2026-09-02 05:12 UTC, Claude `034e23e7`, `docs/specs/boundaries.md` L457)*
    > "validating if an event has a malformed tag is not; almost all code should allow for completely broken events and still work with them"
    *(2026-09-03 08:14 UTC, Claude `6f0b5ae4`, `docs/specs/boundaries.md` L464)*
    > "the whole point of composition is that these higher level crates compose on the primitives and are SIMPLE! they dont need to reinvent the fucking wheel!!! if an even comes to them that's fucking it, it should be decoded, we are not going to check in this crate \"is this signature fucking valid?\""
    *(2026-08-24 13:37 UTC, Pi `01a03010`, `docs/specs/boundaries.md` L93)*

- **FR-003 (Live read-only resolution over `fava` with typed references, relay hints, replacement, deletion, and cache reads)**: `fava-napplets` MUST resolve manifests live over `fava` using typed `fava-primitives` references (no internal Bech32), supporting additive relay hints, automatic replaceable/addressable updates, NIP-09 deletion and malformed-replacement retraction, subscription teardown on drop, offline/cache queries, and reactive author discovery.
  - Verbatim quotes:
    > "/speckit-assess-decide option A, or now. slug=nip-5d-napplets"
    *(2026-11-30, `digdig` `49306/transcript^22`)*
    > "npub (any bech32) is outward-facing decoration; internally it should be a pubkey. Nothing internal should use bech32 encoding, bech32 encodings are to show something to the user or to receive something from a user"
    *(2026-07-28 20:16 UTC, Claude `e818c1a1`, `docs/specs/product.md` L69)*
    > "send agents to review how comparable libraries to fava might have integrated to provide napplets support, like applesauce, or amethyst, and check if there is some DSL, APIs and design patterns to borrow inspiration for on what type of support and idioms/DSLs fava-napplets should provide (adjusted to making it idiomatic to rust and fava, of course)"
    *(2026-11-30, `digdig` `49306/transcript^85`)*

- **FR-004 (Local shell capability compatibility checking)**: Decoded manifests MUST preserve arbitrary declared `R` and `O` capability names without a hardcoded allowlist and let any host shell check whether all required (`R`) capabilities are satisfied by its available capability set without blocking on missing optional (`O`) capabilities.
  - Verbatim quotes:
    > "/speckit-assess-decide option A, or now. slug=nip-5d-napplets"
    *(2026-11-30, `digdig` `49306/transcript^22`, approving Option A's manifest capability declarations)*
    > "what capabilities are possible? or are capabilities something that apps implement? is that right? \"capabilities\"? I think that's how napplets shells provide \"services\"?"
    *(2026-11-30, `digdig` `49306/transcript^118`)*

- **FR-005 (General-purpose host library with Blossom kept separate)**: `fava-napplets` MUST serve any host application with zero Opensidian-specific concepts and MUST keep Blossom downloading/verification completely separate so manifests compose cleanly with `fava-blossom` via `artifact_hash` and `servers`.
  - Verbatim quotes:
    > "I want to have support for napplets (Nip-5d) -- the first consumer would be opensidian"
    *(2026-11-30 09:26 UTC, `digdig` `49306/transcript^0`)*
    > "the blossom work is being done right now btw; it will land in master when its done"
    *(2026-11-30, `digdig` `49306/transcript^31`, `docs/EXPLICIT_REQUIREMENTS.md` L3717)*
    > "you should prioritize around what's RIGHT for all apps; not a fucking SINGLE app, are you insane?"
    *(2026-07-28 15:33 UTC, Claude `e818c1a1`, `docs/specs/product.md` L49)*

### Key Entities

- **`NappletKind`**: Manifest kind (`Snapshot` = `5129`, `Root` = `15129`, `Named` = `35129`).
- **`NappletRef`**: Typed manifest reference (`Snapshot(EventId)`, `Root(PublicKey)`, `Named { author, identifier }`) converting into a `fava::Filter`.
- **`NappletManifest`**: Decoded NIP-5D manifest containing event identity (`id`, `pubkey`, `created_at`, `kind`, `identifier`), `artifact_hash`, `title`, `description`, `required_capabilities`, `optional_capabilities`, `archetypes`, `intents`, `servers`, `icon`, `screenshots`, `preview`, `source`/`source_commit`/`source_archive`, `parent`/`root` lineage, and raw `tags`.
- **`FavaNapplets`**: Extension trait on `fava::Fava` returning composable `LiveQuery<NappletManifest>` handles (`napplet`, `napplets`, `napplets_by`, `napplet_snapshots`, `napplet_lineage`).

---

## Explicitly Excluded & Deferred *(Not in BDD)*

These items are outside Option A or belong to other crates/apps and MUST NOT be implemented in `fava-napplets` or encoded in its BDD suite:

- **Blossom blob fetching, server discovery (`10063`), caching, and artifact SHA-256 verification**: Owned separately by `fava-blossom` (`49306/transcript^22`, `^31`).
- **Host iframe/webview sandboxing, `srcdoc` CSP, and shell UI/editor/settings**: Owned by host apps such as Opensidian (`01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript^3445`, `^3539`, `^3631`, `^3842` are Opensidian app requirements, not `fava-napplets` crate requirements).
- **NAP capability brokering and cross-applet intent dispatch runtime**: Option B (deferred by choosing Option A for now in `49306/transcript^22`).
- **Manifest authoring and publishing**: Deferred under Option A (read-only for now).
- **NIP-89 shell advertisements (`31990`/`31989`), NIP-5A (`nsites`), and `eskema/nostrapps` (`napps`)**: Out of scope (`docs/specs/napplets.md` A9).
- **`fava-repl` napplets commands and showcases**: Requested in `49306/transcript^76`, owned by `fava-repl`.
- **Swift/UniFFI bindings**: Deferred in this initial Rust slice (`docs/specs/napplets.md` A1).
- **PR number references in user-facing README**: Removed per `49306/transcript^81`, `^83`.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following design choices in `crates/fava-napplets/src/` correspond to agent assumptions **A1–A9** in `docs/specs/napplets.md` and are tested in internal unit/integration tests (`src/tests.rs`, `src/live_tests.rs`), **not** promoted as user-authored BDD scenarios:

1. **Crate name and Swift deferral (`docs/specs/napplets.md` A1)**: Naming the crate `fava-napplets` (rather than `fava-nip5d`) and deferring UniFFI bindings were agent decisions aligned with existing concept-based crates.
2. **Pinned NIP-5D draft revision (`docs/specs/napplets.md` A2)**: Pinning a specific draft revision and rejecting legacy NIP-5A fallback were agent decisions.
3. **Kind constant names (`docs/specs/napplets.md` A3)**: Exporting `KIND_NAPPLET_SNAPSHOT`, `KIND_NAPPLET_ROOT`, `KIND_NAPPLET_NAMED` is an agent naming choice.
4. **Fine-grained `x` / `d` rejection rules (`docs/specs/napplets.md` A4)**: Rejecting NIP-5A's `"aggregate"` third-element marker on `x` and exact `ParseError` strings are agent-chosen details (only core kind/`x`/`d` enforcement is in BDD).
5. **Strict `server` origin normalization and deduplication order (`docs/specs/napplets.md` A5)**: Stripping trailing slashes, rejecting paths/queries/fragments/credentials/backslashes on `server` tags, and first-seen deduplication of `R`, `O`, `z`, `server` were designed by agents for clean handoff to `fava-blossom::ServerUrl`.
6. **Detailed optional-tag ignore rules and NAP-INTENT helpers (`docs/specs/napplets.md` A6)**: `NappletIcon::extension()` (`"png"`/`"jpg"`/`"webp"`), `NappletConvention` (`napplet:<archetype>/<action>`) parsing, `eligible_intents`/`supports_intent`/`is_intent_handler_for`, NIP-92 first-space field splitting, repeated-field dropping, `Duration` truncation for preview `duration`, `source-commit` dependency on valid `source`, scp-like git URL validation, HTTPS-only `source-archive`, and `a`/`A` coordinate filtering were agent-designed against NIP-5D details.
7. **Reusing `fava_primitives::ParseError` (`docs/specs/napplets.md` A7)**: Chosen by agents so `Result<NappletManifest, ParseError>` plugs into `SubscribeBuilder::flat_map` without a new error type.
8. **DSL surface added after comparable-library review (`docs/specs/napplets.md` A8)**: Returning `LiveQuery<NappletManifest>`, splitting `napplets_by` (living `15129`+`35129` only) from `manifest_filter` (all three kinds), `NappletFilterExt` (`archetypes`, `intents`, `required_capabilities`, `optional_capabilities`), `napplet_snapshots` (`#a`), and `napplet_lineage` (`#A`) were designed by agents in response to Pablo's open-ended research request (`49306/transcript^85`) without Pablo individually specifying each method.
9. **Option A scope boundaries (`docs/specs/napplets.md` A9)**: Exact list of excluded sibling protocols (`NIP-89`, `NIP-5A`, `napps`).

### Flagged Gaps & Divergences

- **Spec divergence (`napplets_by` vs. `specs/004-nip-5d-napplets/spec.md` US4)**: `specs/004-nip-5d-napplets/spec.md` User Story 4 states that author discovery returns all three kinds (`5129`, `15129`, `35129`), whereas the later `FavaNapplets::napplets_by` implementation (`docs/specs/napplets.md` A8) narrows `napplets_by` to living manifests (`15129` + `35129`) and moves all-three-kinds discovery to `fava.napplets(manifest_filter().authors(...))`. Pablo has not explicitly ruled on this split.
- **Validation strictness tension (A5/A6 vs. under-validation rule)**: `server` origin stripping and strict `source`/`source-archive`/`icon` syntax checks are agent-chosen filters; while they ignore bad optional tags rather than failing manifest decoding, Pablo has not reviewed whether they are stricter than needed.
- **Stale PR references and missing provenance in older docs**: `docs/specs/napplets.md` (A2) and `specs/004-nip-5d-napplets/spec.md` still cite the NIPs PR number (removed from `crates/fava-napplets/README.md` per `49306/transcript^81`/`^83`), and `docs/specs/napplets.md` / `docs/EXPLICIT_REQUIREMENTS.md` still note session ID/timestamps as unavailable even though `digdig` now indexes them under `49306/transcript` (`2026-11-30 09:26 UTC`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-005`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-napplets/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented unit edge cases (A1–A9) or out-of-crate responsibilities (Blossom HTTP, Opensidian UI/sandbox, NAP brokering, manifest publishing).
- **SC-003**: `fava-napplets` retains zero dependencies on `fava-blossom`, HTTP clients, webview runtimes, or Opensidian, and `fava` / `fava-primitives` retain zero awareness of NIP-5D.
- **SC-004**: `cargo test -p fava-napplets --test bdd`, `rustfmt --edition 2024 --check crates/fava-napplets/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-napplets --test bdd -- -D warnings` pass cleanly, with a matching `rust_test(name = "bdd", ...)` target wired in `crates/fava-napplets/BUILD.bazel`.
