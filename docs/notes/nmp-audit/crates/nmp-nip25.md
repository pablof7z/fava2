[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip25`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip25` (163 prod LOC, write-only, 0 tests) |
| **`fava2` counterpart** | None yet (wanted: `fava-reactions`, gated on owner approval) |
| **Verdict** | Wanted capability (`wanted-capabilities.md:247-282, 1491`); gated on owner crate-boundary approval ([Decisions](../decisions.md)) |

## Contents
- [Anatomy & Gap](#anatomy--gap)
- [Owner Decision: `fava-reactions` Scope](#owner-decision-fava-reactions-scope)
- [Where `fava2` Primitives Already Beat `nmp-nip25`](#where-fava2-primitives-already-beat-nmp-nip25)
- [Deliberately Rejected / Do Not Port](#deliberately-rejected--do-not-port)

---

## Anatomy & Gap

| Dimension | `nmp-nip25` | `fava2` Today |
|---|---|---|
| **Status** | Write-only `react(&Event, Option<RelayUrl>, Reaction) -> EventBuilder` (`src/lib.rs:152-162`) | Absent from `crates/`; `docs/notes/wanted-capabilities.md:247-282, 1491` marks `Applies to fava2: yes` |
| **Validation** | `Reaction::emoji()` returns `Result<Self, ReactionError>` refusing `""` and `:shortcode:`, **bypassed** by public `Reaction::Emoji(String)` (`lib.rs:69, 84-93`; `nmp-canary` Finding #25); `Reaction::emoji("+")` succeeds as `Emoji("+")` | Under-validation rule (`docs/specs/boundaries.md:457-464`) |
| **Tagging** | Entity `e`, author-only `p`, `k`; **omits `a` on replaceable kinds** (`tagging.rs:777-793`) | `Draft::tag_event(&Event)` (`fava-event-builder/src/lib.rs:625-642`) handles both replaceable & addressable `a`, `e`, author-only `p`, unsigned `Event`s |
| **NIP-30 emoji** | Refused via `CustomEmojiShortcode` | Should be infallible variant `CustomEmoji { shortcode, url }` |
| **Reads** | **None** (`nmp-canary/src/notifications.rs:88-112` hardcodes kind 7) | Needs tolerant decoder + filter / `LiveQuery` |
| **NIP-29 & NIP-09** | Composes with kind-blind `Group::publish` | Already works out of the box via `SimpleGroupPublish::publish` and generic `fava-events` kind-5 deletion |

---

## Owner Decision: `fava-reactions` Scope

See [Decisions](../decisions.md).

**Gate:** `docs/notes/roadmap.md:403` & `docs/specs/protocols.md:1103-1109` (A21) reserve new protocol crate boundaries for explicit owner approval. When approved (~Scope S, named `fava-reactions`, **not** `fava-nip25`):

1. **Pure builder over `fava-event-builder`:**
   ```rust
   pub const KIND_REACTION: u16 = 7;
   // Reuses Draft::tag_event(target) + ["k", target.kind] + optional ["emoji", shortcode, url]
   pub fn react(target: &Event, content: ReactionContent) -> EventBuilder
   ```
   Composes directly with `fava.publish(draft).start()` and `group.publish(&fava, draft).start()` (`fava-simple-groups/src/lib.rs:178-223`) and works on unsigned pending `Event`s.
2. **Infallible `ReactionContent` with NIP-30:** `Like` (`"+"`), `Dislike` (`"-"`), `Emoji(String)`, `CustomEmoji { shortcode, url }` — zero `ReactionError`.
3. **Tolerant read decoder + filter / `LiveQuery`:** `decode_reaction(&Event) -> Option<Reaction>` (kind 7 only; `""`/`"+"` -> `Like`, `"-"` -> `Dislike`, `:shortcode:` matched to `emoji` tag -> `CustomEmoji`, reads last valid `e` tag per NIP-25), `reactions_filter(&Event) -> Filter`, and `FavaReactions::reactions` mirroring `FavaFollows`.
4. **Outbox read-routing awareness:** `fava-router-outbox` (`crates/routers/outbox/src/lib.rs:616-630`) currently routes reads by `authors` and `#p` only, not `#e`/`#a` (until [Plan `007`](../../../../specs/007-restore-router-hints/plan.md) / `#e` routing). Bare `{ kinds: [7], #e: [id] }` relies on `AppRelays` or `.on_relays(...)`.

---

## Where `fava2` Primitives Already Beat `nmp-nip25`

- **`Event::coordinate()` covers replaceable + addressable** (`fava-primitives/src/lib.rs:58-72`), fixing `nmp-grammar`'s `is_addressable()`-only bug.
- **`Event.sig: Option<Signature>`** eliminates `nmp-canary` Finding #9 (`ReactError::TargetNotSigned` on pending local events).
- **`fava-events` kind-5 deletion** handles retraction uniformly without reaction-specific delete machinery.
- **`fava-simple-groups` is kind-blind** with idempotent `h` tagging and native `PublishBuilder`.

---

## Deliberately Rejected / Do Not Port

| NMP Pattern | Ruling / Evidence |
|---|---|
| Reaction counting / tallies / NIP-45 `COUNT` | Explicitly deferred 2026-10-22 (`48463/transcript^10`: *"I don't want to have support for that yet"*; `wanted-capabilities.md:278, 282`). |
| `ReactionError` / public-variant validation split | Violates under-validation (`docs/specs/boundaries.md:457-464`; `nmp-canary` Finding #25). |
| `unreact` / reaction-specific kind-5 wrapper | Rejected 2026-07-01 (`7257/transcript^11-12`): use generic NIP-09 deletion. |
| `nmp-relations` bucket (`EventRelationSummary`) & group-reaction wrappers | Rejected (`15844/transcript^455`, `docs/specs/boundaries.md:148-154`). |
| `fava-nip25` crate name | Rejected (`docs/specs/protocols.md:185`: concept names, not NIP numbers). |
| Kind-17 external reactions | Defer until a NIP-73 consumer exists. |
