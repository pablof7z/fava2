[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip22`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip22` (974 LOC) + `nmp-grammar/src/tagging.rs` (811 LOC) |
| **`fava2` counterparts** | `fava-event-builder` (~105 LOC for NIP-10 + NIP-22 reply + 15 BDD scenarios), `fava-routing` |
| **Verdict** | `fava2` cleaner & fixes 3 NMP bugs; 2 builder fixes in [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md) + 2 routing fixes in [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) / [Plan 007](../../../../specs/007-restore-router-hints/plan.md) |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes (Plans 012, 006, 007) & Decisions](#actionable-fixes-plans-012-006-007--decisions)
- [Where `fava2` Is Strictly Better](#where-fava2-is-strictly-better)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Dimension | `nmp-nip22` (+ `nmp-grammar`) | `fava2` (`fava-event-builder`, `fava-routing`) |
|---|---|---|
| **Write door** | `compose_comment` + `comment_intent` (allows kind 1111 on kind 1) alongside `reply_to` (`intent.rs:11-45`) | Single `EventBuilder::reply(parent: &Event)` (`fava-event-builder/src/lib.rs:397-477`): kind 1 -> NIP-10, everything else -> kind 1111 NIP-22 |
| **Replaceable targets (`0`, `3`, `10000..=19999`)** | **Bug:** `addressable_coordinate` checks `is_addressable()` only (`tagging.rs:777-793`), omitting `A`/`a` | `Event::coordinate()` covers both replaceable & addressable (`fava-primitives/src/lib.rs:58-72`) |
| **Root scope reading** | 661-LOC `decode_comment` (14-variant `CommentDecodeError`); `ThreadPosition` **bug:** ignores `kind != 1111` and non-parsing `E` tags (`tagging.rs:221-253`) | Tolerant `root_scope_row` checks `parent.kind == 1111` and validates cells (`lib.rs:446-466, 732-756`); **private `ThreadRoot` + propagates duplicate/contradictory roots** |
| **Thread read filter** | `comment_thread_demand` emits `kinds:[1111]` + `#E`/`#A`/`#I` (`demand.rs:19-64`) | None on `master` -> adding `reply_filter(&Event)` in [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md) |
| **Nested `P` routing** | Masked by leaking all parent `p` tags onto child comments (`tagging.rs:640, 661`) | Clean tags (`P` for root, `p` for parent) expose `fava-routing::recipients` skipping `"P"` (`fava-routing/src/lib.rs:62-75`) |
| **External NIP-73 roots** | `CommentRoot::External(Nip73)` (starts & reads `I`/`K`) | Preserves incoming `I`/`K` on replies (`lib.rs:451-456, 738`); starting top-level external root deferred |

---

## Actionable Fixes (Plans `012`, `006`, `007`) & Decisions

### 1. Prevent contradictory root-tag propagation on malformed NIP-22 parents — [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)
- **Where:** `crates/fava-event-builder/src/lib.rs:446-456, 481-494, 732-756`.
- **Bug:** `comment_on` copies every distinct readable `E`/`A`/`I`/`K`/`P` from a kind-1111 parent (propagating two distinct `E` tags, two `K` tags, or `E`+`I` together).
- **Fix:** Extract one root family (`External` -> 1 `I`; `Nostr` -> at most 1 `A` + 1 `E`) and at most 1 `K` (first wins), preserving tag order; update `docs/specs/event-builder.md:313-322` (A14) and `reply_comment.feature`.

### 2. Expose NIP-10/NIP-22 `ThreadRoot`, `ThreadParent`, and `reply_filter` — [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)
- **Where:** `crates/fava-event-builder/src/lib.rs:759` (`ThreadRoot` currently private); `crates/fava/src/filter.rs`.
- **Fix:** Expose `ThreadReference`, `ThreadRoot::of(&Event)`, `ThreadParent::of(&Event)`, `reply_filter(&Event) -> FilterSnapshot` (kind 1 -> `kinds:[1], #e:[id]`; non-kind-1 -> `kinds:[1111]` + `#A` or `#E`), and `From<FilterSnapshot> for fava::Filter`.

### 3. Include uppercase `"P"` in `fava-routing::recipients` for `KIND_COMMENT` (`1111`) — [Plan `006`](../../../../specs/006-outbox-router-correctness/plan.md)
- **Where:** `crates/fava-routing/src/lib.rs:62-75`, `tests.rs:288-310`.
- **Bug:** Nested NIP-22 comments put the root author only in `"P"`, so outbox publish routing never delivers nested comments to the root author's inbox relays.
- **Fix:** Include `"P"` **only when `event.kind == 1111`** (never universally — NIP-57 `9735` uses `"P"` for the zap sender). Update `docs/specs/routing.md:1073`.

### 4. Restore `fava-router-hints` for reply-to-parent-relay routing — [Plan `007`](../../../../specs/007-restore-router-hints/plan.md)
- **Authority:** `17539/transcript^3190` (`docs/EXPLICIT_REQUIREMENTS.md:2652`: *"Not publishing a reply to the relay where the parent event was read is a bug"*); `docs/specs/routing.md:845-855, 1118`.

### 5. Owner Decision & Deferral
- **Automatic relay hints (`fava-event-builder`):** Agent assumption `docs/specs/event-builder.md:249-251` (A11) vs user quotes (`wanted-capabilities.md:310`, `boundaries.md:364`, `1153/transcript^6911`) -> [Decisions](../decisions.md).
- **External NIP-73 top-level roots (`I`/`K`):** Deferred until an app needs top-level URL/podcast comments (see [`nmp-nip73.md`](nmp-nip73.md)).

---

## Where `fava2` Is Strictly Better

- **Fixes 3 concrete NMP bugs:**
  1. Handles replaceable kinds (`0`/`3`/`10000..=19999`) via `Event::coordinate()` (`tagging.rs:777-793` only checked `is_addressable()`).
  2. Checks `parent.kind == 1111` before reading uppercase root tags (`tagging.rs:221-228` misreads non-1111 events like NIP-5D snapshots carrying `"A"`).
  3. Falls back safely on unparseable `["E", "junk"]` (`tagging.rs:226-253` produced rootless comments).
- **Owned `Coordinate` (`splitn(3, ':')`):** Avoids `rust-nostr`'s colon-truncation bug in `d` identifiers (`fava-primitives/src/coordinate.rs:51-63`).
- **Cleaner wire tags:** 2-cell `["A", coord]`/`["a", coord]` (no NMP 4th pubkey cell) and no foreign `p`-tag bleed on NIP-22 replies.

---

## Deliberately Rejected / Superseded

| NMP Mechanism | Ruling / Evidence |
|---|---|
| `compose_comment` / `comment_intent` & kind-1111 on kind-1 | Rejected (`11308/transcript^48-49`, `15848/transcript^253, ^294`, `docs/specs/event-builder.md:65, 336-337`). |
| `fava-publications` owning reply builders | Deleted in `c11cde96`; superseded into `fava-event-builder` (`docs/specs/boundaries.md:1500-1511`). |
| `nostr::Kind` wrapper & 811-LOC `RootScope`/`Modifiers`/`TagOptions` | Replaced by plain `u16` kinds + `Draft` trait (`docs/specs/event-builder.md:135-143`). |
| Carrying parent `p` tags onto NIP-22 replies & mandatory `E` beside `A` at root | Rejected (`docs/specs/event-builder.md:330-334`, `reply_comment.feature:61-81`). |
