# Implementation Plan: Simple Groups and NIP-51 Correctness

- **Branch**: `011-simple-groups-and-nip51-correctness`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Land a focused, independently verifiable correctness PR across `fava-nip51` and `fava-simple-groups` (plus in-repo REPL binding/showcase updates for `fava_simple_groups::List`):

1. Make `SimpleGroupMetadataEdit::private` and `::closed` emit `["public"]` / `["open"]` on `false` and strip opposing markers on every toggle (deferring `restricted`/`hidden` clear markers and kind-9007 `parent` until live Croissant probing).
2. Fix `fava-nip51::matches` for both single-letter differing relay hints and malformed shorter multi-letter rows, and add predicate-matching helpers (`add_item_matching`, `remove_items_matching`, `add_private_item_matching`, `remove_private_items_matching`) on `fava_nip51::List`.
3. Use `RelayUrl` canonical matching and canonical string emission in `fava-simple-groups/src/list.rs` across public and private `group`/`r` edits.
4. Preserve `Option` for unknown private items in `fava-simple-groups/src/list.rs` by splitting `groups()`/`relays()` (public) from `private_groups()`/`private_relays()` (`Option<Vec<...>>`), updating REPL bindings and showcases in the same change.
5. Push `#p` down to the wire in `simple_groups_admined_by` and `simple_groups_membered_by` while retaining the outer `.intersect_by(people, ...)` semijoin and discovery-context binding reuse.
6. Filter empty `""` role cells in `crates/fava-simple-groups/src/reads.rs`.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crates touched | `fava-nip51`, `fava-simple-groups` (plus REPL module/showcase in `examples/fava-repl`) |
| Schema migrations | None |
| Public API delta | `fava_nip51::List` adds 4 predicate helpers; `fava_simple_groups::List` splits public `groups()`/`relays()` from `private_groups()`/`private_relays()` returning `Option`; `simple_groups_admined_by`/`simple_groups_membered_by` add `+ Clone` on `people` (zero UniFFI changes; `List` is not in `fava-simple-groups/src/uniffi.rs`) |
| Validation | Unit & mock-transport tests in `fava-nip51` and `fava-simple-groups`, downstream sanity tests in `fava-follows` and `fava-blossom`, doctests, and `examples/fava-repl` simple-groups script tests (`tools/bazelw test //crates/fava-nip51:... //crates/fava-simple-groups:... //crates/fava-follows:... //crates/fava-blossom:... //examples/fava-repl/...`) |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly enforces `docs/specs/nip51.md` A9 (*"never reports 'no private items' when it does not know"*) and implements the acknowledged `#p` pushdown follow-up in `docs/notes/simple-group-composition.md:118-119`. Keeps unprobed Croissant semantics (`restricted`/`hidden` clear markers, kind-9007 `parent`) out until verified. |
| II. One Owner per Concern | Generic tag-list semantics and predicate helpers stay in `fava-nip51` (still zero kind names, zero tag names). NIP-29 flag toggles, canonical `RelayUrl` row equality, `#p` group-state composition, and admin-role decoding stay in `fava-simple-groups`. Zero edits to `fava`. |
| III. One Way to Do a Thing | `add_item`/`remove_item`/`add_private_item`/`remove_private_item` delegate directly to the predicate helpers (one edit path per section). `fava_simple_groups::List` read accessors mirror its public/private write methods and `fava_nip51::List::tags()`/`private_items()`. |
| IV. Build the Smallest Sound Design | 9-line `matches` fix using `Tag::single_letter_tag()`, 4 small forwarding helpers in `fava-nip51`, 6-line `toggle` helper in `metadata.rs`, 3-line role filter in `reads.rs`, and `+ Clone` pushdown reusing `fava`'s existing `intersect_by` lexical binding machinery with zero edits to `fava`. |
| V. Prefer Clean Breaks to Technical Debt | Replaces `List::groups()`/`relays()`'s silent `None`-flattening directly with clean public + `Option<private>` accessors and updates all in-repository tests, READMEs, and `examples/fava-repl` bindings/showcases in the same change (no deprecated aliases). |

All five constitution principles pass.

## File-by-File Change Plan

### 1. `crates/fava-nip51/src/lib.rs` & `crates/fava-nip51/src/tests.rs`
- Update `matches(item: &Tag, tag: &Tag) -> bool` (`lib.rs:188-191`):
  - If `item.len() <= 1 || tag.len() <= 1`: return `item == tag`.
  - If `tag.single_letter_tag().is_some()`: return `item[..2] == tag[..2]`.
  - Else: return `item.starts_with(tag)`.
- Add `add_item_matching`, `remove_items_matching`, `add_private_item_matching`, `remove_private_items_matching` on `fava_nip51::List` (`lib.rs:115-169`), refactoring `add_item`, `remove_item`, `add_private_item`, and `remove_private_item` to delegate to them.
- Add unit tests in `crates/fava-nip51/src/tests.rs`:
  - Differing relay hints (`["e", id, "wss://a"]` vs `["e", id, "wss://b"]`, `["p", pk, "wss://a"]` vs `["p", pk, "wss://b"]`, `["a", coord, "wss://a"]` vs `["a", coord, "wss://b"]`) deduplicate on add and remove cleanly in both public and private sections.
  - Malformed 2-cell `["group", "pizza"]` neither blocks `add_item(["group", "pizza", "wss://a"])` nor gets removed by `remove_item(["group", "pizza", "wss://a"])`.
  - Predicate helpers respect `UNKNOWN_PRIVATE_ITEMS` refusal on undecrypted events and keep non-string-array JSON rows intact.

### 2. `crates/fava-simple-groups/src/metadata.rs`
- Add `fn toggle(self, when_true: &str, when_false: &str, value: bool) -> Self` (`metadata.rs:167-173`).
- Update `private(self, value: bool)` to call `self.toggle("private", "public", value)` and `closed(self, value: bool)` to call `self.toggle("closed", "open", value)` (`metadata.rs:120-138`).
- Leave `restricted`, `hidden`, and `livekit` on `self.flag(...)` and leave `create_group` unchanged.

### 3. `crates/fava-simple-groups/src/list.rs`
- Add `canonical_relay(relay: &RelayUrl) -> &str`, `matches_group_row(tag: &Tag, id: &str, relay: &RelayUrl) -> bool`, and `matches_relay_row(tag: &Tag, relay: &RelayUrl) -> bool`.
- Update `group_tag` and `relay_tag` (`list.rs:133-139`) to emit `canonical_relay(relay)`.
- Update `add_group`, `remove_group`, `add_private_group`, `remove_private_group`, `add_relay`, `remove_relay`, `add_private_relay`, and `remove_private_relay` (`list.rs:23-72`) to call `fava_nip51::List`'s `*_matching` methods using `matches_group_row` and `matches_relay_row`.
- Delete `rows(&self)` (`list.rs:89-96`).
- Update `groups(&self) -> Vec<SimpleGroup>` and `relays(&self) -> Vec<RelayUrl>` (`list.rs:74-87`) to read only `self.0.tags()`.
- Add `private_groups(&self) -> Option<Vec<SimpleGroup>>` and `private_relays(&self) -> Option<Vec<RelayUrl>>` mapping `self.0.private_items()` through `group_from_tag` / `relay_from_tag`.

### 4. `crates/fava-simple-groups/src/composition.rs`
- Add `+ Clone` to `people: impl Values<PublicKey> + Clone` on `simple_groups_admined_by` and `simple_groups_membered_by` (`composition.rs:12-30`).
- Pass `people.clone()` into `state_groups_on`, construct `let filter = Filter::new().kinds(kind).pubkeys(people);`, and subscribe each deduplicated host with `fava.subscribe(filter.clone()).only_on_relays([host])` (`composition.rs:32-48`).
- Retain `.intersect_by(people, |(person, _)| *person)` as the outer composition step so `people` is bound first in the outer discovery context and unrelated `p` entries in returned roster events stay filtered out.

### 5. `crates/fava-simple-groups/src/reads.rs`
- In `admins(event: &Event)` (`reads.rs:116`), filter out empty strings from `tag.as_slice()[2..]`:
  ```rust
  roles: tag.as_slice()[2..]
      .iter()
      .filter(|role| !role.is_empty())
      .cloned()
      .collect(),
  ```

### 6. Tests, REPL Bindings, and Documentation
- `crates/fava-simple-groups/src/tests.rs`:
  - Update `metadata_edit` test (`tests.rs:187-205`) to assert `row(&["public"])` is emitted on `.private(false)`.
  - Add tests for `.private(true)` over `["public"]`, `.closed(false)` over `["closed"]`, and `.closed(true)` over `["open"]`.
  - Add tests for `List` with trailing-slash & uppercase-host URLs (public and private), malformed 2-cell `["group", "pizza"]`, and `private_groups()` / `private_relays()` returning `None` vs `Some(...)`.
  - Update existing `list.groups()` / `list.relays()` assertions in `private_list_edits_use_the_shared_encryption_path_and_preserve_unknown_rows` (`tests.rs:360-381`) to assert `groups()`/`private_groups()` and `relays()`/`private_relays()`.
- `crates/fava-simple-groups/src/tests/composition.rs`:
  - Assert `transport.reqs()` to group hosts include `#p` matching the selected people, emit zero host `REQ`s when `people` is empty, and never route the `follows` query to group hosts.
- `crates/fava-simple-groups/src/tests/reads.rs`:
  - Add admin role test verifying `["p", hex, ""]` -> `[]` and `["p", hex, "", "moderator", ""]` -> `["moderator"]`.
- `examples/fava-repl/modules/fava_simple_groups/lists.rs`, `examples/fava-repl/modules/fava_simple_groups/README.md`, and `examples/fava-repl/showcase/simple-groups-management/simple-groups-management.fava`:
  - Expose `private_groups()` and `private_relays()` on the REPL `List` binding (returning `Value::Null` for `None`) and update `simple-groups-management.fava` lines 85–106 to assert public vs private accessors truthfully (including `$public_only.private_groups() == null`).
- Documentation updates:
  - `docs/specs/nip51.md` (update A3 for single-letter `[..2]` vs multi-letter one-way prefix + predicate helpers).
  - `crates/fava-nip51/README.md` & `crates/fava-simple-groups/README.md` (update `List` read examples for `private_groups()` / `private_relays()`).
  - `docs/specs/protocols.md` & `docs/notes/simple-group-composition.md` (note `#p` wire pushdown completed).
