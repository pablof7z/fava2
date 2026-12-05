# Implementation Plan: EventBuilder Repost, NIP-22 Root Integrity, and Thread Helpers

- **Branch**: `012-event-builder-repost-and-threads`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land one pragmatically small, self-contained PR that:
1. Adds `KIND_REPOST` (`6`) and `KIND_GENERIC_REPOST` (`16`) to `fava-primitives` and restores `EventBuilder::repost(target: &Event) -> Self` (with UniFFI projection and `repost.feature` anti-threading BDD) in `fava-event-builder`.
2. Tightens NIP-22 root-scope propagation in `EventBuilder::reply` so malformed kind `1111` parents never propagate duplicate or contradictory `A`/`E`/`I`/`K` tags (updating `docs/specs/event-builder.md` A14 and `reply_comment.feature`).
3. Exposes one public `ThreadTarget` enum and pure functions `thread_root(&Event) -> Option<ThreadTarget>`, `thread_parent(&Event) -> Option<ThreadTarget>`, and `reply_filter(&Event) -> FilterSnapshot` in `fava-event-builder` (reusing the same NIP-10/NIP-22 parser as `EventBuilder::reply`), plus `From<FilterSnapshot> for fava::Filter` in `fava`.
4. Records the user's 2026-12-05 ruling and updates stale repost/reply/saved-group documentation across `EXPLICIT_REQUIREMENTS.md`, `wanted-capabilities.md`, `boundaries.md`, `publications.md`, `event-builder.md`, and `crates/fava-event-builder/README.md`.

Leaves `content!` `nprofile` vs `npub` (`event-builder.md` A15) and automatic relay hints (`event-builder.md` A11) untouched as separate owner calls.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Affected crates | `fava-primitives`, `fava-event-builder`, `fava` (no new crates, no new dependencies) |
| Bindings | `crates/fava-event-builder/src/uniffi.rs` adds `uniffi_repost` constructor |
| Documentation | `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/event-builder.md`, `docs/specs/boundaries.md`, `docs/specs/publications.md`, `docs/notes/wanted-capabilities.md`, `crates/fava-event-builder/README.md` |
| Validation | `tools/bazelw test //crates/fava-primitives/... //crates/fava-event-builder/... //crates/fava/...`, `cargo test -p fava-primitives -p fava-event-builder -p fava`, and `cargo test -p fava --features uniffi` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly implements the user's verbatim 2026-09-04 request (`EventBuilder::repost`), 2026-06-30 / 2026-07-29 threading requests, and 2026-12-05 ruling on defensive parsing and non-redundant thread types. Keeps `content!` `npub`/`nprofile` (A15) and automatic relay hints (A11) open for owner rulings. Records new design details (`repost` NIP-70/unsigned content rule, single-root A14 tightening, `ThreadTarget`/`thread_root`/`thread_parent`/`reply_filter` shapes) as numbered assumptions in `docs/specs/event-builder.md`. |
| II. One Owner per Concern | `fava-event-builder` owns semantic tagging, `reply`, `repost`, and thread-tag interpretation (`ThreadTarget`, `thread_root`, `thread_parent`, `reply_filter`); `fava-primitives` owns kind constants and `FilterSnapshot`; `fava` owns `Filter` and its `From<FilterSnapshot>` conversion. `fava-publications` stays completely out of event construction. |
| III. One Way to Do a Thing | `EventBuilder::repost` composes `EventBuilder::tag_event`; `EventBuilder::reply`, `thread_root`, and `thread_parent` share one NIP-10/NIP-22 parser; `reply_filter(&event)` plugs directly into `fava.subscribe(...)` and `fava.query(...)` via `From<FilterSnapshot> for Filter`. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new dependencies, zero `RepostTarget`/`ConstructionError` wrapper types, infallible `EventBuilder::repost(&Event) -> Self`, one single `ThreadTarget` enum with zero duplicated fields, and minimal `From<FilterSnapshot>` conversion. |
| V. Prefer Clean Breaks to Technical Debt | Deletes no-longer-valid private `ThreadRoot` in favor of unified `ThreadTarget` + `thread_root`/`thread_parent`, and deletes stale `fava-publications` builder claims from repository docs in the same change. |

All five constitution principles pass.

## File-Level Implementation Changes

### 1. `crates/fava-primitives`
- `crates/fava-primitives/src/kind.rs`: add `pub const KIND_REPOST: u16 = 6;` and `pub const KIND_GENERIC_REPOST: u16 = 16;`.
- `crates/fava-primitives/src/lib.rs:23-26`: re-export `KIND_REPOST` and `KIND_GENERIC_REPOST`.

### 2. `crates/fava-event-builder`
- `crates/fava-event-builder/src/lib.rs`:
  - Import `KIND_GENERIC_REPOST`, `KIND_REPOST`, `FilterSnapshot`, `SingleLetterTag` from `fava_primitives`.
  - Add `EventBuilder::repost(target: &Event) -> Self`:
    - Choose `KIND_REPOST` (`6`) when `target.kind == KIND_TEXT_NOTE`, else `KIND_GENERIC_REPOST` (`16`).
    - Apply `.tag_event(target)` (covers `a` for replaceable/addressable `target.coordinate()`, 4-cell `e`, and target-author `p` only).
    - When `target.kind != KIND_TEXT_NOTE`, append `["k", "<target.kind>"]` via `tag_unless_referenced`.
    - When `target.sig.is_some()` and `!target.tags.iter().any(|row| row.kind() == "-")`, set `content` to `serde_json::to_string(target).expect(...)`; else keep `""`.
  - Tighten `comment_on` (`:442-477`) via a shared `nip22_scope_rows(event: &Event, uppercase: bool) -> Vec<Tag>` helper:
    - First readable `A`/`E`/`I` (or `a`/`e`/`i`) sets identity family (`External` allows 1 `I`/`i` only; `Nostr` allows at most 1 `A`/`a` and at most 1 `E`/`e`).
    - At most 1 readable `K`/`k` (first wins).
    - Readable `P`/`p` tags kept in order (deduplicated by canonical pubkey via `tag_unless_referenced` in `comment_on`).
    - Returns empty `Vec` if no readable `A`/`E`/`I` (or `a`/`e`/`i`) exists.
    - Preserves original tag order for kept rows.
  - Replace private `struct ThreadRoot` (`:864-902`) with one public `enum ThreadTarget` (`Event`, `Coordinate`, `External`, plus `author()`, `hint()`, `event_id()`, `coordinate()`), `pub fn thread_root(&Event) -> Option<ThreadTarget>`, and `pub fn thread_parent(&Event) -> Option<ThreadTarget>`, covering both NIP-10 (`kind: 1`) and NIP-22 (`kind: 1111`), and call `thread_root(parent)` directly from `reply_to_note`.
  - Add `pub fn reply_filter(target: &Event) -> FilterSnapshot`.
- `crates/fava-event-builder/src/uniffi.rs`:
  - Add `#[uniffi::constructor(name = "repost")] fn uniffi_repost(target: &Arc<Event>) -> Arc<Self>` (right below `uniffi_reply` at `:46-50`).
- `crates/fava-event-builder/tests/features/repost.feature` (new) + `crates/fava-event-builder/tests/bdd.rs`:
  - Add `When the draft reposts the event {word}` and signed/content assertion steps in `bdd.rs`.
  - Cover: kind `1` -> kind `6` + JSON content + no `k`; kind `30023` -> kind `16` + 2-cell `a` + `e` + `p` + `k`; kind `10002` replaceable -> kind `16` + `a` (empty `d`) + `e` + `p` + `k`; kind `1063` regular -> kind `16` + `e` + `p` + `k`; kind `20001` ephemeral -> kind `16` + `e` + `p` + `k`; anti-threading on NIP-10 reply with `root`/`reply` + extra `p` tags; anti-threading on NIP-22 kind `1111` comment with `A`/`E`/`K`/`P`/`a`/`e`/`k`/`p`; NIP-70 `["-"]` protected target -> empty content; unsigned target -> empty content; reposting a repost; post-repost setter chaining (`.set_content("")`, `.created_at(...)`).
- `crates/fava-event-builder/tests/features/reply_comment.feature`:
  - Add malformed-parent scenarios: two distinct `E` tags, two distinct `K` tags, `E` + `I` conflict, `A` + `I` conflict, and valid `A` + `E` with a redundant second `E`.
- `crates/fava-event-builder/src/tests.rs`:
  - Unit tests for `thread_root`, `thread_parent` (NIP-10 marked root+reply, root-only, reply-only, positional 1-tag / 2-tag / 3-tag with `mention` skipped; NIP-22 `A`, `A`+`E`, `E`+`A`, `E`, `I`, malformed parents; non-reply kinds returning `None`), and `reply_filter` verified with `fava_primitives::matches_filter` against events built by `EventBuilder::reply`.
- `crates/fava-event-builder/README.md`:
  - Document `EventBuilder::repost`, `ThreadTarget`, `thread_root`, `thread_parent`, and `reply_filter`.

### 3. `crates/fava`
- `crates/fava/src/filter.rs`:
  - Implement `From<FilterSnapshot> for Filter`, preserving empty `Some(BTreeSet::new())` sets accurately (keeping `subscribe`/`query` signatures on `impl Into<Vec<Filter>>` per `fava.md` A30; E0117 prohibits `From<FilterSnapshot> for Vec<Filter>`).
- `crates/fava/src/filter_tests.rs`:
  - Add round-trip tests (`Filter::from(snapshot)` -> `filter::snapshot(&filter) == snapshot`, including empty `ids`/`authors`/`kinds`/tag sets and `Filter::from(reply_filter(&event))` passed into `fava.subscribe(...)` / `fava.query(...)`).

### 4. Documentation Reconciliation
- `docs/EXPLICIT_REQUIREMENTS.md`:
  - Record Pablo's 2026-12-05 ruling on simplified thread parsing and defensive malformed-event parsing under `## fava-event-builder`.
- `docs/specs/event-builder.md`:
  - Quote Pablo's 2026-12-05 ruling in `## Requested`.
  - Update A8 (`:229-234`) to mark `repost` resolved in `fava-event-builder`.
  - Update A14 (`:317-351`) to document single-root-family + single-`K` propagation on kind `1111` parents.
  - Add A27 (`repost`: kind 6 vs 16, `tag_event` + `k`, JSON content vs NIP-70/unsigned empty content, anti-threading, UniFFI projection), A28 (`ThreadTarget`, `thread_root`, `thread_parent`), and A29 (`reply_filter` + `From<FilterSnapshot> for Filter`).
  - Keep A11 (empty relay hints) and A15 (`content!` `nprofile` vs `npub`) unchanged, noting they remain open owner calls.
- `docs/specs/boundaries.md`:
  - Update A8 (`:1376-1384`), kind ownership (`:1455-1458`), and Master vs rulings #2 (`:1500-1511`) to close `repost` placement in `fava-event-builder` with `KIND_REPOST`/`KIND_GENERIC_REPOST` named in `fava-primitives`.
- `docs/specs/publications.md`:
  - Update A22 (`:1745-1756`) to record `repost` superseded into `fava-event-builder` alongside `reply`.
- `docs/notes/wanted-capabilities.md`:
  - Update `:213`, `:318`, `:1489`, and `:1492` to reflect `fava-event-builder` (`reply`, `repost`, `thread_root`, `thread_parent`, `reply_filter`) and `fava-simple-groups` (saved-group lists `10009`).

## Risks & Mitigations

- **Risk**: Changing `comment_on` root-tag extraction could accidentally drop `A`+`E` pairing or reorder `P`/`A`/`K` tags expected by existing `reply_comment.feature` scenarios (such as `reply_comment.feature:65-77`, where `P` precedes `A` precedes `K`).
  - **Mitigation**: Keep the original iteration order over `parent.tags`, filtering only conflicting root families or duplicate `A`/`E`/`I`/`K` kinds; run the entire existing `reply_comment.feature` suite unchanged first.
- **Risk**: `Filter::from(FilterSnapshot)` dropping empty `Some(BTreeSet::new())` fields could silently widen an impossible filter into an unconstrained filter.
  - **Mitigation**: Explicitly convert `Some(set)` via `filter = filter.ids(set)` (which stores an empty `BTreeSet` slot), and assert round-trip equality for `matches_nothing()` snapshots in `filter_tests.rs`.
- **Risk**: Accidentally touching `content!` `Target::Event` or `Target::PublicKey` while editing `crates/fava-event-builder/src/lib.rs`.
  - **Mitigation**: Keep `Content::__mention` (`:165-207`) and `content_mentions.feature` completely unmodified in this PR.
