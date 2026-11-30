[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip73`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip73` (229 LOC, 1 consumer: `nmp-nip22`, 0 tests) |
| **`fava2` counterpart** | None; `fava-event-builder` already preserves `I`/`K` root tags on replies (`lib.rs:451-456, 738`) |
| **Verdict** | **Defer.** Do not build `fava-nip73` now (0 callers, 0 requirements in `docs/EXPLICIT_REQUIREMENTS.md` / `wanted-capabilities.md`). |

---

## What `nmp-nip73` Actually Contains

- Single file (`crates/nmp-nip73/src/lib.rs:1-229`) with 3 variants only (`PodcastEpisode(String)`, `Url(String)`, `General { value, kind }`) — zero ISBN/geohash/hashtag/blockchain/DOI variants — plus 4-variant `Nip73Error` and `impl RootScope for Nip73`.
- Extracted from `nmp-nip22` in `1c4bbb2e` for an anticipated second consumer (NIP-25 kind 17) that never shipped; unreachable via `nmp` facade except through `nmp-nip22`.

### Verified Bugs in `nmp-nip73`
1. **Web round-trip `PartialEq` bug (`pablof7z/nmp#1878`, `docs/known-gaps.md:114-121`):** `Nip73::url(...)` produces `Nip73::Url(...)`, while `nmp-nip22::decode_comment` decodes `"web"` tags into `Nip73::General { value, kind: "web" }` (`nmp-nip22/src/decode.rs:480-488`), so `decoded.root == composed_root` is `false`.
2. **Public enum bypasses validation:** Doc claims private constructor-validated payloads (`lib.rs:19-52`), yet all 3 enum variants are `pub`, allowing `Nip73::Url("garbage".into())`.
3. **Edge cases:** `podcast_episode` double-prefixes if given `"podcast:item:guid:..."` (`lib.rs:111-116, 180-182`); `url()` accepts non-HTTP schemes (`mailto:`, `ftp:`) under `K = "web"` (`lib.rs:134-138`).

---

## Current `fava2` Coverage

- **Continuing external threads works:** `EventBuilder::reply` preserves non-empty `I` and `K` root tags verbatim without adding a bogus `P` tag (`crates/fava-event-builder/src/lib.rs:451-456, 732-740`; `reply_comment.feature:121-133`).
- **Querying external threads works:** `FilterSnapshot::custom_tag(SingleLetterTag::from_char('I'), ...)` (`crates/fava-primitives/src/{tag.rs:36-42, filter.rs:164-180}`).
- **Only unbuilt piece:** Typed constructors for starting a *top-level* kind-1111 comment on a URL or podcast GUID (still possible today with raw `Draft::tag(Tag::custom(...))`).

---

## Deferred Design Rules (If a Consumer Ever Arrives)

| Keep | Avoid |
|---|---|
| Canonicalize on **write** (`podcast:item:guid:` prefix; WHATWG URL normalize + drop `#fragment`, keep path case & query). | Variant-based enum `PartialEq` (`Url` vs `General`): store one canonical `(i: String, k: String)` struct with private fields and explicit constructors (`url`, `podcast_episode`, `raw`). |
| **Never re-canonicalize on read:** preserve wire `(I, K)` verbatim so threads stay attached to other clients. | Strict decode-time rejection of bare GUIDs (violates `docs/specs/boundaries.md:461-466`). |
| Refuse speculative NIP-73 table enumeration. | Speculative standalone crate without owner approval (`docs/notes/roadmap.md:403`, `docs/specs/boundaries.md:233`). |
| Guard against `"podcast:item:guid:"` double-prefix; restrict `"web"` to `http`/`https`. | Duplicating `RootScope` tag emission across crates (`nmp-nip22/src/root.rs:150-153`). |
