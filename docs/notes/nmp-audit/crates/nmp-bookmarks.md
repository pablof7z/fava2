[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-bookmarks`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-bookmarks` (485 prod LOC: 344 LOC materializer ceremony; public-only; 0 tests) |
| **`fava2` counterparts** | `fava-nip51` (194 LOC, foundation); `fava-bookmarks` wanted (`wanted-capabilities.md:196-216, 1489`) |
| **Verdict** | `fava-nip51` foundation strictly superior; 2 list fixes in [Plan 011](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) + `fava-bookmarks` gated on owner approval ([Decisions](../decisions.md)) |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes (Plan 011) & Owner Decision](#actionable-fixes-plan-011--owner-decision)
- [Where `fava2` Is Strictly Better (6 Bugs in `nmp-bookmarks`)](#where-fava2-is-strictly-better-6-bugs-in-nmp-bookmarks)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Dimension | `nmp-bookmarks` | `fava2` (`fava-nip51` + typed list pattern) |
|---|---|---|
| **Footprint** | 485 prod LOC (`items.rs` 115 + `writes.rs` 344) for public-only kind 10003 | Shared `fava-nip51` (194 LOC); per-kind wrappers ~100–170 LOC (`fava-follows`, `fava-simple-groups/src/list.rs`) |
| **Private items** | **None** (`items.rs:4-10`) | Full NIP-04/NIP-44 read, NIP-44 write upgrade, fail-closed `BuildError::Refused`, `fava-encryption-store-fs` decrypt-once cache |
| **Startup wiring** | Required `Engine::new_with_capabilities(..., vec![bookmark_capability()])` (`writes.rs:64-66`) | Zero registration (`docs/specs/protocols.md` A22) |
| **Write model** | Immediate `engine.publish` (`writes.rs:78-127`), reads `engine.session()`, 108-LOC JSON op codec, no batching | Pure `Draft` -> `EventBuilder` -> `fava.publish(list)` (`fava-nip51/src/lib.rs:45-61`); zero runtime/signer deps |
| **Read scope** | Active account only (`current_account_bookmarks_demand`) | Any `impl Values<PublicKey>` (`fava.current_pubkey()`, fixed keys, nested `LiveQuery`) |
| **Differing relay hints on `e`** | Ignored cell 2 on match (`writes.rs:317-326`) | **Bug on `master`:** `fava-nip51::matches` duplicates on add & misses on remove -> fixed in [Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) |

---

## Actionable Fixes ([Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md)) & Owner Decision

### 1. Fix `fava-nip51::matches` differing relay hints — [Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md)
- **Where:** `crates/fava-nip51/src/lib.rs:188-191`.
- **Bug:** With `item = ["e", id, "wss://a"]` and `tag = ["e", id, "wss://b"]`, `item.starts_with(tag) || tag.starts_with(item)` is `false` — `add_item` appends a duplicate `e` row and `remove_item` fails to remove it.
- **Fix:** Compare `item[..2] == tag[..2]` for single-letter tags (`Tag::single_letter_tag().is_some()`), one-way `item.starts_with(tag)` for multi-letter tags, and add `*_matching` predicate helpers.

### 2. Preserve `Option` for unknown private items in typed list wrappers — [Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md)
- **Where:** `crates/fava-simple-groups/src/list.rs:75-96` (side finding surfaced by this audit).
- **Fix:** Split public `groups()`/`relays()` from `private_groups()`/`private_relays() -> Option<Vec<...>>` per `docs/specs/nip51.md:204-207` (A9). Apply the same discipline to `fava-bookmarks`.

### 3. Owner Decision: Build `fava-bookmarks` (~100–130 LOC on `fava-nip51`) — [Decisions](../decisions.md)
- **Gate:** `docs/notes/roadmap.md:403` & `docs/specs/protocols.md:1103-1109` (A21).
- **Shape honoring `1911/transcript^4634` & `1911/transcript^4578`:**
  - `KIND_BOOKMARKS: u16 = 10003`, `BookmarkList(fava_nip51::List)` implementing `Draft`, `From<&Event>`, `From<&Decrypted>`.
  - Single `bookmark_event(&Event)` / `unbookmark_event(&Event)` (+ private variants) branching on `event.coordinate()` — *"only a single fucntion, regardless of replaceable or not"*; **no** `BookmarkListEdit`, **no** `.materializers`, **no** `.by(my_public_key)`, **no** `BookmarkActionError`.
  - Read/write canonicalization parity: check `event.kind == 10003`, enforce `row[1] == id.to_hex()` for `e` and `row[1] == coord.to_string()` for `a`, lowercase `t`, keep `r` verbatim.
  - Typed `public_items()` / `private_items() -> Option<Vec<BookmarkItem>>` and 3-line `FavaBookmarks::bookmarks(authors: impl Values<PublicKey>) -> LiveQuery<...>`.
- *(Stale `docs/notes/wanted-capabilities.md:213, 1489` still claiming saved-group lists are absent is cleaned in [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md).)*

---

## Where `fava2` Is Strictly Better (6 Bugs in `nmp-bookmarks`)

- **Complete public + private NIP-51 + decrypt-once cache** vs public-only `nmp-bookmarks`.
- **Six defects inside `nmp-bookmarks` itself:**
  1. `parse_bookmarks_tolerant` (`items.rs:61-96`) never checks `event.kind == 10003`.
  2. `e` read accepts uppercase hex (`items.rs:68`) while write match requires lowercase (`writes.rs:325`), breaking remove/dedup.
  3. `Hashtag` doc claims lowercasing (`items.rs:36-38`), but code neither lowercases nor folds case (`items.rs:85-86`, `writes.rs:336`).
  4. `BookmarksList` doc claims order-insensitive set equality (`items.rs:23-25`), yet stores unsorted `Vec` with derived `PartialEq` (`items.rs:46-49`).
  5. `Address` drops cell-2 relay hints on read and write (`items.rs:77-83`, `writes.rs:309`).
  6. `publish_operation` reads `engine.session().current_pubkey` (recorded as a violation in NMP's own `docs/known-gaps.md:9-18`).

---

## Deliberately Rejected / Superseded

| `nmp-bookmarks` Mechanism | Ruling / Evidence |
|---|---|
| `ReplaceableMaterializer`, `bookmark_capability()`, startup registration | Rejected (`1911/transcript^4634`, `docs/specs/boundaries.md:481, 495`, `docs/specs/protocols.md` A22). |
| Semantic-op rebasing & 108-LOC JSON wire codec | Killed (`10090/transcript^3`, `1153/transcript^5617`, `docs/specs/protocols.md:515`, `docs/specs/nip51.md` A8). |
| `BookmarkActionError` enum | Rejected (`docs/specs/protocols.md:475-478`, `docs/specs/nip51.md` A10). |
| Protocol reading `engine.session()` & publish-only verbs | Rejected (`docs/specs/boundaries.md:219, 223`). |
| Active-account-only demand & duplicated per-crate list edits | Superseded by `impl Values<PublicKey>` and shared `fava-nip51` (`48997/transcript^572`). |
