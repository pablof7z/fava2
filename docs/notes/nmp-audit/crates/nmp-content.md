[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-content`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-content` (864 LOC, 0 tests, 1 caller reading only `blocks.len()`) |
| **`fava2` counterparts** | Write-side only: `fava-event-builder` (`content!`), `fava-nip19` |
| **Verdict** | **Defer / do not port.** Read-side rendering is out of scope (`wanted-capabilities.md:460`); `parse.rs` is untested and full of bugs. 1 write-side spec-drift call in [Decisions](../decisions.md). |

## Contents
- [Side-by-Side](#side-by-side)
- [Owner Decision: `content!` `nprofile` vs `npub` (With Critical Trap Warning)](#owner-decision-content-nprofile-vs-npub-with-critical-trap-warning)
- [Verified Defects in `nmp-content`](#verified-defects-in-nmp-content)
- [Deferred Rules & Rejected Patterns](#deferred-rules--rejected-patterns)

---

## Side-by-Side

| Dimension | `nmp-content` (+ `nmp-grammar`) | `fava2` (`fava-event-builder`, `fava-nip19`) |
|---|---|---|
| **Direction** | Read-side parser (`parse_content`, 864 LOC) + write-side `text!` (`nmp-grammar/src/text.rs`) | Write-side `content!` (`fava-event-builder/src/lib.rs:42-57, 165-207`) + bidirectional `fava-nip19` (all 7 variants) |
| **Write mentions/quotes** | `text!` encodes every `&Event` as `nevent` (wrong for 3xxxx) and omits `p` tag (`text.rs:68-124`) | `content!` encodes replaceable/addressable `&Event` as `naddr` + `q` + `p`, regular `&Event` as `nevent` + `q` + `p`, with draft-wide dedup |
| **NIP-19 types** | Hex `String`s + lossy `u16` kind (`nmp-grammar/src/nip19.rs:25-51`); strips lowercase `"nostr:"` only | Owned `PublicKey`/`EventId` + `u32` kind (`fava-nip19/src/lib.rs:14-43`); bare Bech32 only |
| **Dependencies** | `nmp-grammar`, `nostr`, `pulldown-cmark`, `regex` | Zero `nostr`, zero `pulldown-cmark`, zero `regex` |
| **Hard caps** | `MAX_CONTENT_BYTES = 256 * 1024` truncation (`parse.rs:15`) | None |

---

## Owner Decision: `content!` `nprofile` vs `npub` (With Critical Trap Warning)

See [Decisions](../decisions.md).

- **Cross-crate spec drift (verified in [Verification](../verification.md)):**
  - `crates/fava-event-builder/src/lib.rs:167-173` encodes bare `Target::PublicKey` as empty `Nip19::Nprofile { public_key, relays: Vec::new() }`, matching `docs/specs/event-builder.md:67-69` (A15) and `content_mentions.feature:3, 14, 44, 51, 59` (written 2026-10-27).
  - One day later (2026-10-28), `crates/fava-nip19/src/lib.rs:176-190` (`Nip19::encode_pubkey`, `docs/specs/nip19.md:78-83` A8) specified encoding empty `relays` as `Nip19::Npub` (*"so a caller never writes an `Nprofile` with no hints"*).
- **Critical warning on any fix:** If reconciling A15 to `npub`, **do NOT delegate `Target::Event` blindly to `fava_nip19::Nip19::encode_event`**. `Nip19::encode_event` (`crates/fava-nip19/src/lib.rs:152-155`, `docs/specs/nip19.md:68-71` A7) restricts `naddr` to `is_addressable` (`30000..=39999`), whereas `content!` (`fava-event-builder/src/lib.rs:174-186`, `content_mentions.feature:22-29`) intentionally encodes replaceable kinds (`0`, `3`, `10000..=19999`) as `naddr` via `event.coordinate()`.
- *(Adjacent minor friction, not urgent: `fava-nip19::decode` rejects `"nostr:"` prefixes while `content!` emits `"nostr:..."`; and `content!` is a Rust macro unavailable directly in Swift/REPL until a non-macro `Content` builder is added.)*

---

## Verified Defects in `nmp-content`

`parse.rs` was written once (`f7044dcb`, 2026-07-13) and never fixed:
1. **Uppercase `NOSTR:` always fails:** `reference_regex` uses `(?i)` (`parse.rs:625`), but `nmp-grammar::nip19::decode` uses case-sensitive `strip_prefix("nostr:")` (`nip19.rs:83`), emitting false `MalformedReference`.
2. **Word-interior false positives:** Missing word boundaries match `footnote12` / `keynote100` as `note1...` (`parse.rs:625`).
3. **CRLF breaks paragraphs & `Standalone`:** `find_paragraph_end` checks only `\n\n` (`parse.rs:56, 82, 589`), collapsing `\r\n\r\n` (present in `fava-primitives/tests/corpus.jsonl:6`).
4. **Markdown images flattened or dropped:** `Tag::Image` aliases `active_link` (`parse.rs:270`), turning `![alt](url)` into `InlineNode::Link` and silently dropping `![](url)`.
5. **`SourceRange` drift / OOB:** Computes offsets on `pulldown-cmark`'s unescaped `Event::Text` (`parse.rs:154-155, 469`), drifting on `&amp;` / escapes and exceeding `content.len()` on `\0` -> U+FFFD.
6. **Broken nested Markdown, hashtags, and URLs:** `in_item` is a `bool` not a depth (`parse.rs:110`); `#nostr-dev` truncates at `-` (`parse.rs:639`); URLs strip balanced `)` breaking Wikipedia links (`parse.rs:521-529`).
7. **Missing Nostr syntax:** No NIP-30 custom emoji (takes `&str`, not tags), no media grouping, no Djot/AsciiDoc, no NIP-84 highlights.

---

## Deferred Rules & Rejected Patterns

| Pattern | Verdict | Rationale / Evidence |
|---|---|---|
| Read-side `fava-content` crate | **Defer** | Out of scope (`docs/notes/wanted-capabilities.md:460`: *"rendering is a UI concern"*); build only when a real UI consumer drives the contract. |
| Purity + UTF-8 `Range<usize>` byte spans | **Keep (if ever built)** | Never trigger fetches from parsing (`docs/specs/boundaries.md:322-324`, `docs/specs/profile.md:63-66`); reuse `fava-nip19::Nip19`; scan Nostr tokens (`nostr:`, hashtags, NIP-30 `:shortcode:` from tags) with a small byte scanner (no `regex`), case-insensitive `nostr:`, CRLF support, balanced URL parens. |
| `MAX_CONTENT_BYTES = 256 KiB` | **Reject** | Violates no-invented-limits rule (`docs/specs/boundaries.md:449-451`, `docs/specs/product.md:465-472`). |
| Lossy `pulldown-cmark` block/inline AST | **Reject** | Rejected by user (`16440/transcript^1862, ^1887`); platforms own Markdown/Djot rendering. |
| `ContentSession` / `HydrationPolicy` / `ReferenceDemandPlan` | **Reject** | Twice gutted in NMP as SRP violations (`2bde76b3`, `8b78a39a`, `17183/transcript^10428`). |
