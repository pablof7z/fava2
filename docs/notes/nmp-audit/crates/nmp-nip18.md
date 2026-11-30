[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip18`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip18` (50 LOC over `nmp-grammar::entity_rows`) |
| **`fava2` counterpart** | `fava-event-builder` (`repost` currently absent; deleted in `c11cde96`) |
| **Verdict** | Restore `EventBuilder::repost(target: &Event)` in [Plan 012](../../../../specs/012-event-builder-repost-and-threads/plan.md), avoiding 3 real bugs in `nmp-nip18` |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes (Plan 012) & Owner Decision](#actionable-fixes-plan-012--owner-decision)
- [Where `fava2` Is Strictly Better (3 Bugs in `nmp-nip18`)](#where-fava2-is-strictly-better-3-bugs-in-nmp-nip18)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Dimension | `nmp-nip18` (+ `nmp-grammar`) | `fava-event-builder` (`master` -> [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)) |
|---|---|---|
| **Owner** | Standalone 50-LOC micro-crate `nmp-nip18` | `EventBuilder::repost(target: &Event)` inside `fava-event-builder` (with `KIND_REPOST` = 6, `KIND_GENERIC_REPOST` = 16 in `fava-primitives`) |
| **Target type** | Signed `&nostr::Event` only (pending rows fail: `nmp-canary` Finding #9) | `&Event` (`sig: Option<Signature>` works for signed & pending events; infallible, no `RepostTarget`/`ConstructionError`) |
| **`a` tag** | **Bug 1:** `is_addressable()` only (drops replaceable `0`/`3`/`10000..=19999`). **Bug 2:** malformed 4-cell `["a", coord, relay, author]` (`tagging.rs:748-750, 777-780`) | `Event::coordinate()` covers both replaceable & addressable; 2-cell `["a", coord]` (or 3-cell with hint) |
| **`p` tag** | **Bug 3:** passes `&TagOptions::default()` -> copies **all** `p` tags from reposted event (`nmp-nip18/src/lib.rs:45`, `tagging.rs:549-570`) | Author `["p", target.pubkey]` only via `Draft::tag_event` (`fava-event-builder/src/lib.rs:625-642`) |
| **`k` tag** | Emitted on both kind 6 and kind 16 | Emitted on kind 16 (`target.kind != KIND_TEXT_NOTE`) |
| **`content`** | Always `""` | `serde_json::to_string(target)` when `target.sig.is_some()` and no NIP-70 `["-"]` tag; else `""` |
| **Quotes (`q`)** | Excluded; `nmp-grammar::text!` always emits `nevent` (no `naddr`, no `p`) | Excluded; `fava-event-builder::content!` emits `naddr`/`nevent` + `q` + `p` |

---

## Actionable Fixes ([Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)) & Owner Decision

### 1. Restore `EventBuilder::repost(target: &Event) -> Self` — [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)
- **Authority:** Requested verbatim 2026-09-04 (`1153/transcript^6944`, `docs/specs/publications.md:634-639`, `docs/EXPLICIT_REQUIREMENTS.md:2540-2541`); deleted with `fava-publications/src/construction.rs` in `c11cde96`; open at `docs/specs/event-builder.md:220`.
- **Shape:**
  ```rust
  // kind 6 for kind 1; kind 16 + ["k", kind] for all other kinds
  // reuses .tag_event(target): 2-cell "a" (replaceable + addressable), "e", author-only "p"
  // content = JSON(target) if target.sig.is_some() && no NIP-70 ["-"] tag, else ""
  EventBuilder::repost(&target)
  ```
- **BDD & UniFFI:** Add `uniffi_repost` (`crates/fava-event-builder/src/uniffi.rs`) and `tests/features/repost.feature`, including `nmp-nip18`'s valuable **anti-threading regression** (reposting a NIP-10 reply or NIP-22 comment names only the reply itself — never its thread root, no `root`/`reply` markers, no carried `p` tags).

### 2. Clean stale docs — [Plan `012`](../../../../specs/012-event-builder-repost-and-threads/plan.md)
- `docs/notes/wanted-capabilities.md:318` still claims `fava-publications` builds `reply(&EventTarget)` / `repost(&RepostTarget)`. Reconcile along with `docs/specs/{event-builder,boundaries,publications}.md`.

### 3. Owner Decision: Automatic relay hints on `e`/`a` tags — [Decisions](../decisions.md)
- **Verified provenance:** Hardcoded `""` relay hints (`crates/fava-event-builder/src/lib.rs:170..719`) are an **agent assumption** (`docs/specs/event-builder.md:249-251` A11), whereas the user repeatedly requested automatic relay hints (`docs/notes/wanted-capabilities.md:310`, `docs/specs/boundaries.md:364`, `1153/transcript^6911`). Delivery relays (`group.publish`) were superseded, not tag relay hints. Confirm whether `fava-event-builder` should accept `&EventWithRelays` / optional hints without introducing `MissingRelayHint` failures.

---

## Where `fava2` Is Strictly Better (3 Bugs in `nmp-nip18`)

1. **No foreign `p`-tag spam:** `nmp-nip18/src/lib.rs:45` forgot `.without_carried_mentions()`, leaking every `p` tag from the target note (even `nmp-grammar/src/tagging.rs:140-141` warned against this).
2. **Replaceable `a` tags work:** `nmp-grammar/src/tagging.rs:777-780` skips kinds `0`/`3`/`10000..=19999`, producing kind-16 reposts with neither `a` tag nor JSON content. `fava-primitives::Event::coordinate()` handles both replaceable and addressable kinds.
3. **Valid `a`-tag arity:** `nmp-grammar/src/tagging.rs:748-750` emits malformed 4-cell `["a", coord, relay, author]`; `fava-primitives::Tag::coordinate` emits 2/3 cells.
4. **Unified `Event` + richer `content!` + plain `u16` kinds + draft-wide dedup** (`crates/fava-event-builder/src/lib.rs:174-202, 481-494`).

---

## Deliberately Rejected / Superseded

| NMP / Legacy Pattern | Ruling / Evidence |
|---|---|
| Standalone `nmp-nip18` micro-crate | Rejected (`docs/specs/protocols.md:185`: NIP numbers do not define crate boundaries). |
| `RepostTarget`, `EventTarget`, `ConstructionError::{UnsignedTarget, MissingRelayHint}` | Audited & removed (`755/transcript^276`, `c11cde96`, `docs/specs/boundaries.md:457-464`). |
| Placing `repost`/`reply` in `fava-publications` or re-exporting via `nmp::nip18` | Superseded (`48743/transcript^2329`, NMP `7043b459`, `docs/specs/boundaries.md:1500-1511`). |
| Wrapped `nostr::Kind` type | Rejected 2026-11-04 (`docs/specs/event-builder.md:135-143`, commit `32640494`). |
| Feed-side hardcoded NIP-18 expansion | Reframed as generic pointer indirection (`10215/transcript^8`, `SortedQuery`, `docs/specs/feed.md:318-319` A12). |
