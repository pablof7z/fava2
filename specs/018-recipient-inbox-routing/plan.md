# Implementation Plan: Publication Recipient Inbox Routing

- **Branch**: `018-recipient-inbox-routing`
- **Date**: 2026-12-03
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Enforce publication recipient inbox routing rules in `fava_routing::recipients` (extracted from `006-outbox-router-correctness` Slice 2): exclude `kind:3` (`KIND_CONTACT_LIST`) and replaceable list kinds `10_000..=19_999`, include uppercase `"P"` tags alongside lowercase `"p"` tags only on `kind:1111` (`KIND_COMMENT`), and return an empty set when the combined deduplicated set of valid recipient pubkeys reaches 5 or more (`>= 5`; at most 4 allowed). Add unit tests in `fava-routing` and integration tests in `fava-router-outbox` and `fava-router-fallback`, and reconcile `docs/specs/routing.md` (mark A36–A38 built and remove the unmet bullet).

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-routing` (implementation, docs, unit tests), `fava-router-outbox` (integration tests), `fava-router-fallback` (integration tests) |
| Dependencies added | None (`KIND_COMMENT` and `KIND_CONTACT_LIST` already exist in `fava-primitives`) |
| Public API changes | None (behavioral refinement of existing `pub fn fava_routing::recipients(event: &Event) -> BTreeSet<PublicKey>`) |
| Validation | `cargo test -p fava-routing -p fava-router-outbox -p fava-router-fallback` and `tools/bazelw test //crates/fava-routing/... //crates/routers/outbox/... //crates/routers/fallback/...` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly implements the user's 2026-12-03 09:08 UTC ruling (Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; recorded in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md` A36–A38). |
| II. One Owner per Concern | `fava-routing::recipients` owns publication recipient selection once; both `fava-router-outbox` and `fava-router-fallback` consume it directly with zero duplicated filtering logic. |
| III. One Way to Do a Thing | Every built-in and custom publication router uses `fava_routing::recipients(&event)` as the single recipient-extraction door. |
| IV. Build the Smallest Sound Design | Zero new crates, zero new types, zero trait changes; pure function refinement in `crates/fava-routing/src/lib.rs` (~25 lines). |
| V. Prefer Clean Breaks to Technical Debt | Replaces the unconditional `p`-tag scan directly with zero feature flags or legacy compatibility paths. |

All five constitution principles pass.

## Planned Code Changes

### 1. `crates/fava-routing/src/lib.rs`, `tests.rs`, & `README.md`

- **`crates/fava-routing/src/lib.rs`**:
  - Import `KIND_COMMENT` and `KIND_CONTACT_LIST` from `fava_primitives`.
  - Define `const MAX_INBOX_RECIPIENTS: usize = 4;` (events with `len() > MAX_INBOX_RECIPIENTS`, i.e., `>= 5` distinct valid pubkeys, return an empty set).
  - Update `pub fn recipients(event: &Event) -> BTreeSet<PublicKey>`:
    - Return `BTreeSet::new()` immediately if `matches!(event.kind, KIND_CONTACT_LIST | 10_000..=19_999)`.
    - Scan `event.tags`: match `"p"`, plus `"P"` only when `event.kind == KIND_COMMENT`; parse `values.get(1)` with `PublicKey::from_hex`.
    - Insert into a `BTreeSet<PublicKey>` (deduplicating valid pubkeys); if `recipients.len() > MAX_INBOX_RECIPIENTS`, return `BTreeSet::new()`.
  - Update the doc comment on `recipients` and `crates/fava-routing/README.md` to describe the kind exclusion, `< 5` limit, and `kind:1111` `"P"` rule.
- **`crates/fava-routing/src/tests.rs`**:
  - Keep `publication_recipients_read_hex_p_tags_only` passing on `KIND_TEXT_NOTE`.
  - Add unit tests covering:
    - `kind:3` (`KIND_CONTACT_LIST`) and `10_000`, `10_002`, `19_999` returning empty; boundary kinds `9_999` and `20_000` still returning recipients.
    - 4 distinct valid `p` tags returning all 4; 5 distinct valid `p` tags returning empty.
    - 5 duplicate `p` tags for 1 pubkey plus malformed `p` tags returning that 1 pubkey.
    - `kind:1111` (`KIND_COMMENT`) returning both uppercase `"P"` and lowercase `"p"` (including deduplicated `"P"`/`"p"` counted together: 4 distinct allowed, 5 distinct returns empty).
    - Non-comment kinds (`kind:1`, `kind:9735`) ignoring uppercase `"P"`.

### 2. `crates/routers/outbox/src/lib.rs` — Outbox Integration Tests

- Add async integration tests in `crates/routers/outbox/src/lib.rs` verifying:
  - Publishing a `kind:3` contact list, a `kind:10000` replaceable list, or a `kind:1` event with 5 distinct `p` tags spawns zero indexer `REQ`s for those `p`-tagged pubkeys (only the author is queried/routed, plus indexers for `kind:3`/`10000`).
  - Publishing a nested `kind:1111` comment with `["P", root_author]` and `["p", parent_author]` routes to both `root_author`'s and `parent_author`'s read relays.

### 3. `crates/routers/fallback/src/tests.rs` — Fallback Integration Tests

- Add tests in `crates/routers/fallback/src/tests.rs` verifying:
  - Publishing a `kind:3`, `kind:10002`, or `kind:1` with 5 distinct `p` tags emits no fallback destination once the author is covered by an earlier destination.
  - Publishing a `kind:1111` comment with `["P", root_author]` triggers fallback when `root_author` is uncovered and stays silent once both author and `root_author` are covered.

### 4. Spec Reconciliation (`docs/specs/routing.md`)

- Mark `docs/specs/routing.md` A36, A37, and A38 as `built` (replacing `pending implementation`).
- Remove the first bullet (`Excluding kind:3, list kinds (10_000..=19_999), and events with >= 5 p tags from publication recipient routing ...`) from `## Design` -> `### Requested, not met by master`.
