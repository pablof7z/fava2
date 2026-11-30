[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Protocols & Builders

**Scope:** `nmp-nip02`, `nmp-nip29`, `nmp-nip18`, `nmp-nip22`, `nmp-nip25`, `nmp-nip73`, `nmp-nipc7`, `nmp-bookmarks`, `nmp-content` vs `fava-event-builder`, `fava-nip51`, `fava-nip19`, `fava-follows`, `fava-simple-groups`, `fava-primitives`, `fava-routing`.

## Contents
- [Summary](#summary)
- [Crate Map](#crate-map)
- [Actionable Fixes (Plans 011 & 012 + Routing Cross-Links)](#actionable-fixes-plans-011--012--routing-cross-links)
- [Owner Decisions](#owner-decisions)
- [Deferred & Rejected](#deferred--rejected)

---

## Summary

- **`fava2` eliminates NMP's per-NIP sprawl and materializer machinery:** `fava-nip51` (194 LOC) + `fava-event-builder` (`Draft`, `reply`, `content!`) + `fava-follows` (205 LOC) + `fava-simple-groups` (859 core LOC vs 3,726 LOC in `nmp-nip29`) deliver full public + encrypted list editing, kind-blind group composition, and unsigned-event support with **zero** startup registration and **zero** bespoke protocol error enums.
- **Two focused PR plans close verified bugs and missing builders:**
  - [Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md): 6 fixes across `fava-nip51` and `fava-simple-groups` (kind-9002 `public`/`open` flags, `fava-nip51::matches` prefix/hint bugs, `RelayUrl` canonical list matching, `private_groups()`/`private_relays()` `Option`, `#p` wire pushdown, empty admin role filtering).
  - [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md): `EventBuilder::repost(target: &Event)`, malformed NIP-22 parent root-tag tightening, public `ThreadRoot`/`ThreadParent`/`reply_filter`, and stale doc cleanup.
  - Cross-domain routing fixes from `nmp-nip22`: uppercase `"P"` in `fava-routing::recipients` for `kind:1111` ([Plan `006`](../../../../specs/006-outbox-router-correctness/plan.md)) and restoring `fava-router-hints` ([Plan `007`](../../../../specs/007-restore-router-hints/plan.md)).
- **Owner decisions (`../decisions.md`):** creating new crates (`fava-reactions`, `fava-bookmarks` — gated by `docs/notes/roadmap.md:403`), monotonic `created_at` floor (`docs/specs/protocols.md:1009-1012` A5 withdrawal), `fava-event-builder` automatic relay hints (agent assumption `docs/specs/event-builder.md:249-251` A11 vs user quotes), `content!` bare `PublicKey` `nprofile` vs `npub` (`event-builder.md` A15 vs `nip19.md` A8), and one-call `fava-follows` follow/unfollow + cold-start wipe guard.

---

## Crate Map

| NMP Crate | `fava2` Counterpart(s) | Verdict | Plan / Decision |
|---|---|---|---|
| [`nmp-nip02`](../crates/nmp-nip02.md) | `fava-follows`, `fava-nip51` | `fava2` cleaner; 2 UX/monotonicity calls | [Decisions](../decisions.md) |
| [`nmp-nip29`](../crates/nmp-nip29.md) | `fava-simple-groups`, `fava-nip51` | `fava2` 4× smaller + encrypted; 6 fixes | [Plan 011](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) |
| [`nmp-nip18`](../crates/nmp-nip18.md) | `fava-event-builder` (target) | Restore `EventBuilder::repost`; avoid 3 NMP bugs | [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md) · [Decisions](../decisions.md) |
| [`nmp-nip22`](../crates/nmp-nip22.md) | `fava-event-builder`, `fava-routing` | `fava2` cleaner; 2 builder fixes + 2 routing fixes | [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md) · [Plan 006](../../../../specs/006-outbox-router-correctness/plan.md) · [Plan 007](../../../../specs/007-restore-router-hints/plan.md) |
| [`nmp-nip25`](../crates/nmp-nip25.md) | None yet (wanted: `fava-reactions`) | Wanted; owner gate before creating crate | [Decisions](../decisions.md) |
| [`nmp-bookmarks`](../crates/nmp-bookmarks.md) | `fava-nip51` (wanted: `fava-bookmarks`) | Foundation ready; 2 list fixes + owner gate | [Plan 011](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) · [Decisions](../decisions.md) |
| [`nmp-nip73`](../crates/nmp-nip73.md) | `fava-event-builder` (preserves `I`/`K`) | Defer (0 callers / 0 requirements) | Deferred |
| [`nmp-content`](../crates/nmp-content.md) | `fava-event-builder` (`content!`), `fava-nip19` | Defer / do not port (out of scope, buggy parser) | Deferred · [Decisions](../decisions.md) |
| [`nmp-nipc7`](../crates/nmp-nipc7.md) | `fava-event-builder` (`.kind(9)` + `content!`) | Reject / do not port (4 LOC, 0 callers, wrong tag) | Rejected |

---

## Actionable Fixes (Plans `011` & `012` + Routing Cross-Links)

| Plan | Crate(s) | Concrete Changes |
|---|---|---|
| [Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) | `fava-nip51`, `fava-simple-groups` | 1. Kind-9002 `edit_metadata` emits `["public"]`/`["open"]` on `false` and strips opposing marker (defer `restricted`/`hidden` & kind-9007 `parent` pending Croissant probe).<br>2. Fix `fava-nip51::matches` for single-letter differing relay hints and malformed 2-cell prefixes; add `*_matching` helpers.<br>3. Canonical `RelayUrl` matching & emission in `fava-simple-groups::List`.<br>4. Split `groups()`/`relays()` (public) from `private_groups()`/`private_relays() -> Option<Vec<...>>`.<br>5. Wire `#p` pushdown in `simple_groups_admined_by` / `simple_groups_membered_by`.<br>6. Drop empty `""` roles in `admins()`. |
| [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md) | `fava-primitives`, `fava-event-builder`, `fava` | 1. Add `KIND_REPOST` (`6`) / `KIND_GENERIC_REPOST` (`16`) and `EventBuilder::repost(target: &Event)` (+ UniFFI + `repost.feature`).<br>2. Restrict NIP-22 root-tag propagation on malformed kind-1111 parents to one root family + one `K`.<br>3. Expose `ThreadReference`, `ThreadRoot`, `ThreadParent`, `reply_filter(&Event)` + `From<FilterSnapshot> for fava::Filter`.<br>4. Clean stale `fava-publications` builder / saved-group claims in `docs/notes/wanted-capabilities.md`. |
| [Plan `006`](../../../../specs/006-outbox-router-correctness/plan.md) | `fava-routing` | Include uppercase `"P"` in `recipients(event)` **only when `event.kind == 1111`** (do not apply to NIP-57 `9735`). |
| [Plan `007`](../../../../specs/007-restore-router-hints/plan.md) | `fava-router-hints` | Restore reply/reaction routing to parent's observed relays via `Arc<dyn EventCache>`. |

---

## Owner Decisions

| Decision | Key Verified Context | Ref |
|---|---|---|
| **New protocol crates: `fava-reactions` & `fava-bookmarks`** | Both wanted (`wanted-capabilities.md:196-216, 247-282`), absent in `crates/`, gated by `docs/notes/roadmap.md:403` & `docs/specs/protocols.md:1103-1109` (A21). No reaction counting (`48463/transcript^10`), no `.materializers`, no `BookmarkListEdit`, no per-crate error enums. | [Decisions](../decisions.md) |
| **Monotonic `created_at` floor on replaceable/addressable drafts** | `EventBuilder::from(&event)` drops `created_at` (`lib.rs:290-299`); same-second edits lose ~50% on `EventId` tie-break and 100% under positive clock skew. User floated `best-known + 1` in `17539/transcript^12930`; `docs/specs/protocols.md:1009-1012` (A5) withdrew the `fava-follows`-only stamp. Needs reconciliation in `fava-publications` (or guarded `source.pubkey == author` floor). | [Decisions](../decisions.md) |
| **Automatic relay hints in `fava-event-builder`** | Hardcoded `""` relay hints (`fava-event-builder/src/lib.rs:170..719`) are an **agent assumption** (`docs/specs/event-builder.md:249-251` A11), whereas the user repeatedly requested automatic relay hints (`wanted-capabilities.md:310`, `boundaries.md:364`, `1153/transcript^6911`). | [Decisions](../decisions.md) |
| **`content!` bare `PublicKey`: `nprofile` vs `npub`** | Cross-crate spec drift: `event-builder.md` A15 + `content_mentions.feature` (2026-10-27) emit empty `nprofile`; `nip19.md` A8 (`Nip19::encode_pubkey`, 2026-10-28) emits `npub` when relays are empty. **Warning:** never blindly delegate `Target::Event` to `Nip19::encode_event`, which restricts `naddr` to `30000..=39999` and would break replaceable kinds (`0`, `3`, `10000..=19999`). | [Decisions](../decisions.md) |
| **One-call `fava-follows` follow/unfollow + Swift writes + wipe guard** | Requested (`protocols.md:19-23, 135-144`; `swift-bindings.md:649-653` #8); without rebasing (`protocols.md` A5), `FollowList::new().follow(bob)` before kind-3 arrives wipes the remote list (`48994/transcript^218`). | [Decisions](../decisions.md) |

---

## Deferred & Rejected

| Item | Status | Reason |
|---|---|---|
| `fava-nip73` | **Defer** | Zero callers or requirements; `fava-event-builder` already preserves `I`/`K` on replies. If built later, use canonical `(i, k)` struct (never `Url` vs `General` enum equality) and never re-canonicalize on read. |
| `fava-content` | **Defer** | Out of scope (`wanted-capabilities.md:460`: *"rendering is a UI concern"*). Never copy `MAX_CONTENT_BYTES = 256 KiB` or lossy `pulldown-cmark` AST flattening. |
| `nmp-nipc7` | **Reject** | 4 executable LOC, 0 callers even in `nmp-canary`, and `chat_reply` emits `e` instead of NIP-C7's `q`. |
| `ReplaceableMaterializer`, startup registration, semantic-op rebasing, binary/JSON op codecs | **Reject** | Explicitly killed (`10090/transcript^3`, `1911/transcript^4634`, `1153/transcript^5617`, `protocols.md` A5/A22). |
| Per-NIP micro-crates, protocol error enums, protocol-owned author selection, `RelayScope`, `Evidence` | **Reject** | Violates standing user rulings (`protocols.md:185, 475-479, 565-606`, `boundaries.md:219, 233, 457-464`). |
