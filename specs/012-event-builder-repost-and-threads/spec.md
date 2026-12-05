# Feature Specification: EventBuilder Repost, NIP-22 Root Integrity, and Thread Helpers

- **Feature Branch**: `012-event-builder-repost-and-threads`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Input**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `012-event-builder-repost-and-threads`)

## Problem & Goal

Apps built on `fava2` currently hit four concrete gaps in event construction and threading:

1. **Missing repost builder**: `EventBuilder::repost(&Event)` was requested verbatim by the user (`1153/transcript^6944`, [Explicit Requirements](../../docs/EXPLICIT_REQUIREMENTS.md#L2540-L2541), [Publications](../../docs/specs/publications.md#L634-L639)), deleted in `c11cde96` with `crates/fava-publications/src/construction.rs`, and left explicitly open in [fava-event-builder](../../docs/specs/event-builder.md#L220) A8. No crate currently builds NIP-18 kind `6` or kind `16` repost drafts.
2. **Contradictory NIP-22 root propagation**: `EventBuilder::reply(&parent)` on a malformed kind `1111` comment currently copies every distinct `E`, `A`, `I`, and `K` tag from the parent (`crates/fava-event-builder/src/lib.rs:446-456, 481-494, 732-756`), propagating conflicting root identities (such as two distinct `E` tags, two `K` tags, or both `E` and `I`) into newly built child comments.
3. **Private thread parsing and missing reply-thread filter helper**: `ThreadRoot` (`crates/fava-event-builder/src/lib.rs:759`) is private and handles only NIP-10 `kind: 1` `e` tags; no crate exposes NIP-10/NIP-22 thread root/parent reading or a reply-thread filter helper (`docs/notes/wanted-capabilities.md:300-314`), forcing every app to hand-parse thread tags and duplicate NIP-10 vs NIP-22 filter selection.
4. **Stale documentation**: `docs/notes/wanted-capabilities.md:213, 318, 1489, 1492`, `docs/specs/boundaries.md:1376-1384`, `docs/specs/publications.md:1717-1728`, and `docs/specs/event-builder.md:220` still describe `repost` as open or claim `fava-publications` builds replies/reposts and that saved-group lists are absent.

This feature delivers one small, independently landable slice across `fava-event-builder`, `fava-primitives`, `fava` (for `From<FilterSnapshot> for Filter` ergonomics), and repository docs.

### Explicit Non-Goals (Separate Owner Calls)

The following verified items touch open product policy and are intentionally excluded from this plan:

- **`fava-event-builder` automatic relay hints** ([fava-event-builder](../../docs/specs/event-builder.md#L249-L251) A11): `tag_event`, `reply`, `repost`, and `content!` continue writing empty relay hints (`""` where a later slot is filled; omitted on `a`) until the user decides whether `fava-event-builder` should accept `EventWithRelays` / populate relay hints.
- **`content!` bare `PublicKey` (`nprofile` vs `npub`)** ([fava-event-builder](../../docs/specs/event-builder.md#L364-L368) A15 vs [fava-nip19](../../docs/specs/nip19.md#L78-L83) A8): resolving the cross-crate spec drift stays a separate owner call. In particular, `Target::Event` MUST NOT be blindly delegated to `fava_nip19::Nip19::encode_event`, which restricts `naddr` to `30000..=39999` and would break `content!`'s intentional `naddr` encoding of replaceable kinds (`0`, `3`, `10000..=19999`).
- **Monotonic `created_at` floor for replaceable drafts** ([Protocols](../../docs/specs/protocols.md#L1009-L1012) A5): separate owner call.

## User Scenarios & Testing

### User Story 1 — Build a NIP-18 Repost Draft from Any Event (Priority: P1)

An app user reposts a text note (`kind: 1`), a long-form article (`kind: 30023`), a replaceable event (`kind: 0` or `kind: 10002`), a regular non-text event (`kind: 1063`), a reply note, or a NIP-22 comment (`kind: 1111`). The app calls `EventBuilder::repost(&target)` (and `EventBuilder.repost(target)` in Swift) and receives an ordinary editable `EventBuilder` ready to publish through `fava.publish(...)`.

**Why this priority**: Directly fulfills the user's explicit 2026-09-04 request (`EventBuilder::repost(some_other_event)`) and closes the last open builder item in `boundaries.md` A8 and `event-builder.md` A8.

**Independent Test**: Run `crates/fava-event-builder/tests/features/repost.feature` via `tools/bazelw test //crates/fava-event-builder:bdd` covering kind 1, regular non-kind-1, replaceable, addressable, ephemeral, NIP-70 protected, unsigned, and reply/comment targets (verifying anti-threading rules), plus UniFFI compilation checks.

**Acceptance Scenarios**:

1. **Given** a signed kind `1` text note by Alice, **When** the caller builds `EventBuilder::repost(&note)`, **Then** the draft has kind `6` (`KIND_REPOST`), tags `["e", "<note.id>", "", "<alice>"]` and `["p", "<alice>"]`, no `k` tag, and `content` equal to the serialized JSON of `note`.
2. **Given** a signed kind `30023` addressable article by Alice with `["d", "post"]`, **When** the caller builds `EventBuilder::repost(&article)`, **Then** the draft has kind `16` (`KIND_GENERIC_REPOST`), tags `["a", "30023:<alice>:post"]` (valid 2-cell tag), `["e", "<article.id>", "", "<alice>"]`, `["p", "<alice>"]`, and `["k", "30023"]`, and `content` equal to the serialized JSON of `article`.
3. **Given** a signed replaceable event (such as kind `10002` by Alice), **When** the caller builds `EventBuilder::repost(&relays)`, **Then** the draft has kind `16`, includes `["a", "10002:<alice>:"]`, `["e", "<relays.id>", "", "<alice>"]`, `["p", "<alice>"]`, and `["k", "10002"]`.
4. **Given** a signed regular non-kind-1 event (such as kind `1063` by Alice), **When** the caller builds `EventBuilder::repost(&file)`, **Then** the draft has kind `16`, tags `["e", "<file.id>", "", "<alice>"]`, `["p", "<alice>"]`, and `["k", "1063"]`, with no `a` tag.
5. **Given** a kind `1` reply carrying NIP-10 `"root"`/`"reply"` `e` tags and multiple `p` tags (Alice, Bob, Carol), OR a kind `1111` NIP-22 comment carrying `A`/`E`/`I`/`K`/`P` root tags and `a`/`e`/`k`/`p` parent tags, **When** the caller builds `EventBuilder::repost(&target)`, **Then** the repost does NOT copy any thread root tags, emits NO `"root"` or `"reply"` markers on its `e` tag, and `p`-tags ONLY the target's author (anti-threading).
6. **Given** a signed event carrying a NIP-70 protected tag `["-"]`, OR an unsigned event (`sig == None`), **When** the caller builds `EventBuilder::repost(&target)`, **Then** the draft has empty `content` `""` while retaining the exact NIP-18 kind and tags.
7. **Given** any repost draft, **When** the caller chains `EventBuilder` / `EventBuilderExt` setters such as `.set_content("")`, `.created_at(...)`, or `.tag(...)`, **Then** all ordinary builder setters apply and `finalize` produces a valid event.

---

### User Story 2 — Prevent Contradictory Root Tag Propagation on Malformed NIP-22 Parents (Priority: P1)

An app replies to an existing kind `1111` comment received from the network whose tags are malformed (for example, carrying two distinct `E` tags, two distinct `A` tags, two distinct `I` tags, both `E` and `I`, or two distinct `K` tags). `EventBuilder::reply(&parent)` emits a clean single-root NIP-22 comment without duplicating or contradicting the root scope.

**Why this priority**: Stops `fava2` clients from amplifying malformed relay data into newly signed contradictory comments.

**Independent Test**: Run `crates/fava-event-builder/tests/features/reply_comment.feature` covering duplicate `E`, duplicate `A`, duplicate `I`, conflicting `E`+`I` / `A`+`I`, duplicate `K`, and valid `A`+`E` pairing.

**Acceptance Scenarios**:

1. **Given** a kind `1111` parent carrying two distinct readable `E` tags, **When** `EventBuilder::reply(&parent)` runs, **Then** only the first readable `E` tag is copied into the child draft.
2. **Given** a kind `1111` parent carrying two distinct readable `K` tags, **When** `EventBuilder::reply(&parent)` runs, **Then** only the first readable `K` tag is copied.
3. **Given** a kind `1111` parent carrying both a readable `E` (or `A`) tag and a readable `I` tag, **When** `EventBuilder::reply(&parent)` runs, **Then** the first readable root identity family wins and the conflicting family tag is dropped.
4. **Given** a kind `1111` parent carrying one readable `A` tag and one readable `E` tag (an addressable root plus its version id), **When** `EventBuilder::reply(&parent)` runs, **Then** both that `A` and that `E` are preserved in parent order, while any additional `A`, `E`, or `I` tag is dropped.
5. **Given** all existing valid scenarios in `reply_comment.feature`, **When** `EventBuilder::reply(&parent)` runs, **Then** every existing scenario output remains unchanged.

---

### User Story 3 — Read Thread Root/Parent and Build Reply-Thread Filters (Priority: P2)

An app displays a note, article, or comment thread. Without writing NIP-10 or NIP-22 tag parsers or duplicating kind-selection logic, the app reads an event's thread root and direct parent via `thread_root(&event)` and `thread_parent(&event)` (returning `Option<ThreadTarget>`) and opens a live subscription or cache query for replies using `reply_filter(&target)`.

**Why this priority**: Eliminates repeated NIP-10/NIP-22 tag parsing in apps (`docs/notes/wanted-capabilities.md:300-314`) and lets `EventBuilder::reply` and callers share one single owner for thread interpretation with one non-redundant `ThreadTarget` type.

**Independent Test**: Unit tests in `fava-event-builder` verifying `thread_root`, `thread_parent`, and `reply_filter` across NIP-10 marked/positional notes, NIP-22 comments (event, coordinate, external roots, malformed parents), and non-reply kinds, plus a `fava` test passing `Filter::from(reply_filter(&event))` into `fava.subscribe(...)` and `fava.query(...)`.

**Acceptance Scenarios**:

1. **Given** a kind `1` reply (marked `root`+`reply`, marked `root`-only, marked `reply`-only, or deprecated positional `e` tags with `mention` skipped), **When** the app calls `thread_root(&event)` and `thread_parent(&event)`, **Then** root and direct parent `ThreadTarget::Event` (`id`, `kind: Some(1)`, optional `hint`, and optional `author`) match NIP-10 rules identically to `EventBuilder::reply`.
2. **Given** a kind `1111` comment on an event (`E`), coordinate (`A`, with or without accompanying `E`), or external identifier (`I`), **When** the app calls `thread_root(&event)` and `thread_parent(&event)`, **Then** the uppercase root scope and lowercase parent scope are returned as `ThreadTarget` using the same single-root rules as `EventBuilder::reply`.
3. **Given** a root kind `1` note (no usable `e` tags), a kind `1111` comment with no readable root tags, or any other kind (e.g., `kind: 30023` or `kind: 1063`), **When** the app calls `thread_root(&event)`, **Then** it returns `None`.
4. **Given** any target event, **When** the app calls `reply_filter(&target)`, **Then**:
   - for `kind == 1`, it returns `FilterSnapshot` matching `kinds: [1]` and `#e: [target.id]`;
   - for replaceable/addressable targets (`target.coordinate().is_some()`), it returns `FilterSnapshot` matching `kinds: [1111]` and `#A: [coordinate]`;
   - for `kind == 1111`, it returns `FilterSnapshot` matching `kinds: [1111]` and `#e: [target.id]`;
   - for any other regular/ephemeral kind, it returns `FilterSnapshot` matching `kinds: [1111]` and `#E: [target.id]`.
5. **Given** a `FilterSnapshot` returned by `reply_filter(&target)`, **When** the app passes `Filter::from(reply_filter(&target))` to `fava.subscribe(...)` or `fava.query(...)`, **Then** it compiles and matches replies built by `EventBuilder::reply(&target)` without manual field copying.

---

### User Story 4 — Reconcile Stale Capability and Spec Docs (Priority: P3)

A contributor or agent reading repository specs and capability notes finds accurate ownership statements for `repost`, `reply`, thread helpers, and saved-group lists.

**Why this priority**: Prevents downstream specs and contributors from acting on obsolete `fava-publications` builder references.

**Independent Test**: Inspect diffs across the four doc files and confirm zero remaining claims that `fava-publications` owns `reply`/`repost` or that `fava-simple-groups` saved-group lists are absent.

**Acceptance Scenarios**:

1. **Given** `docs/notes/wanted-capabilities.md:213, 318, 1489, 1492`, **When** updated, **Then** it accurately records `fava-event-builder`'s `reply`, `repost`, `thread_root`/`thread_parent`, and `reply_filter`, and records `fava-simple-groups` for saved-group lists (`10009`).
2. **Given** `docs/specs/boundaries.md:1376-1384, 1455-1458, 1500-1503`, `docs/specs/publications.md:1745-1756`, `docs/specs/event-builder.md`, and `docs/EXPLICIT_REQUIREMENTS.md`, **When** updated, **Then** all specs agree that `repost` lives in `fava-event-builder` alongside `reply`, record the 2026-12-05 ruling on simplified thread parsing and defensive parsing, document the tightened A14 root rule, and record the new assumptions for `repost`, `ThreadTarget` (`thread_root`/`thread_parent`), and `reply_filter`.

### Edge Cases

- **Reposting a repost (`kind: 6` or `kind: 16`)**: Treated as a non-kind-1 regular event -> produces `kind: 16` with `e`, `p`, and `k` (`"6"` or `"16"`), never inheriting the inner repost's tags.
- **Reposting an addressable event whose `d` tag is empty or absent**: `target.coordinate()` yields `"<kind>:<pubkey>:"`, matching `tag_event` and `reply`.
- **NIP-70 protected tag check**: Any tag with `tag.kind() == "-"` (e.g., `["-"]`) suppresses embedding `target`'s JSON in `content`, yielding `content == ""`.
- **Malformed NIP-22 parent with unreadable first root tag followed by readable root tag**: Unreadable tags (`["E"]`, `["A", "junk"]`, `["I", ""]`) are skipped before selecting the winning root family, preserving existing `reply_comment.feature:181-200` behavior.
- **NIP-10 positional parent with 1 vs 2+ `e` tags**: With 1 unmarked `e` tag `[e0]`, both `thread_root` and `thread_parent` return `e0`; with 2+ unmarked `e` tags `[e0, e1, e2]` (skipping any `mention`-marked tags), `thread_root` returns `e0` and `thread_parent` returns `e2`.
- **`Filter::from(FilterSnapshot)` with empty sets**: Preserves `Some(BTreeSet::new())` semantics (so `matches_nothing()` filters stay non-matching rather than becoming unconstrained).

## Requirements

### Functional Requirements

- **FR-001**: Define `pub const KIND_REPOST: u16 = 6;` and `pub const KIND_GENERIC_REPOST: u16 = 16;` in `fava-primitives` (`crates/fava-primitives/src/kind.rs`, re-exported at crate root), following `KIND_COMMENT` and `KIND_RELAY_LIST` (`docs/specs/boundaries.md:1455-1458`).
- **FR-002**: Implement `EventBuilder::repost(target: &Event) -> Self` in `fava-event-builder` producing `KIND_REPOST` (`6`) for `target.kind == KIND_TEXT_NOTE` and `KIND_GENERIC_REPOST` (`16`) otherwise; tagging via `tag_event(target)` (emitting valid 2-cell `a` for any `target.coordinate()`, 4-cell `e`, and target-author `p` only) plus `["k", "<target.kind>"]` when `target.kind != KIND_TEXT_NOTE`; setting `content` to `serde_json::to_string(target)` when `target.sig.is_some()` and `target` has no `"-"` (NIP-70) tag, else `""`.
- **FR-003**: Project `EventBuilder::repost` through UniFFI in `crates/fava-event-builder/src/uniffi.rs` as `#[uniffi::constructor(name = "repost")] fn uniffi_repost(target: &Arc<Event>) -> Arc<Self>`.
- **FR-004**: Add executable BDD coverage in `crates/fava-event-builder/tests/features/repost.feature` (and step bindings in `tests/bdd.rs`) covering all target kinds, NIP-70/unsigned content suppression, and anti-threading (reply and comment targets).
- **FR-005**: Tighten NIP-22 root-scope extraction in `fava-event-builder` so a malformed kind `1111` parent propagates at most one root identity family (`I` alone, or `A` with optional single `E`, or `E` with optional single `A` — first readable family wins) and at most one readable `K` tag; update `docs/specs/event-builder.md` A14 and `crates/fava-event-builder/tests/features/reply_comment.feature`.
- **FR-006**: Expose one public `ThreadTarget` enum (`Event`, `Coordinate`, `External`, with zero duplicated fields and convenience accessors `author()`, `hint()`, `event_id()`, `coordinate()`) and two pure functions `pub fn thread_root(event: &Event) -> Option<ThreadTarget>` and `pub fn thread_parent(event: &Event) -> Option<ThreadTarget>` in `fava-event-builder`, covering both NIP-10 (`kind: 1`) and NIP-22 (`kind: 1111`), sharing the exact parsing logic used internally by `EventBuilder::reply`.
- **FR-007**: Expose `pub fn reply_filter(target: &Event) -> FilterSnapshot` in `fava-event-builder` selecting NIP-10 (`kind: 1`, `#e`) or NIP-22 (`kind: 1111`, `#A` / `#E` / `#e`) from `target`, and implement `From<FilterSnapshot> for fava::Filter` in `fava` (preserving `fava.md` A30's `impl Into<Vec<Filter>>` signatures; Rust's orphan rule E0117 prohibits `From<FilterSnapshot> for Vec<Filter>`) so `fava.subscribe(Filter::from(reply_filter(&target)))` and `fava.query(Filter::from(reply_filter(&target)))` work without manual field copying.
- **FR-008**: Record the user's 2026-12-05 ruling in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/event-builder.md`, and update stale documentation in `docs/notes/wanted-capabilities.md`, `docs/specs/boundaries.md`, `docs/specs/publications.md`, `docs/specs/event-builder.md`, and `crates/fava-event-builder/README.md`.
- **FR-009**: Leave `content!` `nprofile` vs `npub` (`event-builder.md` A15) and empty relay hints (`event-builder.md` A11) untouched as separate owner calls, and never delegate `Target::Event` in `content!` to `fava_nip19::Nip19::encode_event`.

### Key Entities

- **`KIND_REPOST` / `KIND_GENERIC_REPOST`**: `u16` kind constants (`6` and `16`) in `fava-primitives`.
- **`EventBuilder::repost`**: Infallible constructor in `fava-event-builder` (with UniFFI projection).
- **`ThreadTarget`**: Single public enum naming a thread root or direct parent (`Event`, `Coordinate`, or `External`) with no duplicated fields, returned by `thread_root(&Event)` and `thread_parent(&Event)`.
- **`reply_filter`**: Pure function returning a `FilterSnapshot` for replies to a target event.

## Success Criteria

- **SC-001**: `tools/bazelw test //crates/fava-primitives/... //crates/fava-event-builder/... //crates/fava/...` passes cleanly, including the new `repost.feature` and tightened `reply_comment.feature` BDD scenarios and doctests.
- **SC-002**: `EventBuilder::repost` passes with `--features uniffi` checks (`fava-event-builder/src/uniffi.rs` and `fava --features uniffi`).
- **SC-003**: `fava-event-builder` adds zero new crate dependencies (`fava-primitives` + `fava-nip19` only; no dependency on `fava`).
- **SC-004**: `EventBuilder::reply`, `thread_root`, and `thread_parent` share one single NIP-10 and NIP-22 parser with zero duplicated tag-matching rules.
- **SC-005**: Stale repost/reply/saved-group claims in `wanted-capabilities.md`, `boundaries.md`, `publications.md`, and `event-builder.md` are reconciled consistently.
