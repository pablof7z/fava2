# Research & Design Decisions: Publication Recipient Inbox Routing

## 1. Gating `kind:3` / `10_000..=19_999` / `>= 5` `p`-Tag Fan-Out and NIP-22 Uppercase `"P"`

- **Evidence**:
  - User ruling `11277/transcript^2` (2026-06-19): `kind:3` and any `kind:1xxxx` must not publish to `p`-tagged users' inbox relays.
  - User ruling `11725/transcript^27` (2026-07-11; `docs/specs/routing.md:17`): *"if an event has more than 10 p-tags or if the event is a kind:3 or kind:1xxxx we don't publish in their inbox relays"*.
  - **Superseding user ruling** (2026-12-03 09:08 UTC, Antigravity session `bd09f2b9-fa71-49fb-9960-3656d021cba5`; recorded in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/routing.md` A36–A38): *"when there are many p-tags in an event it shouldn't be delivered to their p-tagged recipients; and kind:3 nor any kind of list (10xxx) should either regardless of the number of p-tags. For non-list we should have a limit of maybe 5 p-tags -- if >= 5 p-tags we dont route to the p-tagged people."*
  - `crates/fava-event-builder/src/lib.rs` (`reply_comment.feature`): nested `KIND_COMMENT` (`1111`, NIP-22) replies place the root author exclusively in uppercase `"P"`, while other kinds such as NIP-57 `kind:9735` zap receipts use uppercase `"P"` for the zap sender rather than a recipient.
- **Decision**: Place all publication recipient filtering inside `fava_routing::recipients(event)` (`crates/fava-routing/src/lib.rs`):
  1. Return an empty `BTreeSet` when `matches!(event.kind, KIND_CONTACT_LIST | 10_000..=19_999)` (`docs/specs/routing.md` A36).
  2. Accept uppercase `"P"` tags **only** when `event.kind == KIND_COMMENT` (`1111`), combined with lowercase `"p"` in the same deduplicated set (`docs/specs/routing.md` A38).
  3. Return an empty `BTreeSet` when the deduplicated set of valid recipient pubkeys has 5 or more entries (`len() > MAX_INBOX_RECIPIENTS` with `MAX_INBOX_RECIPIENTS = 4`, i.e., `>= 5`; `docs/specs/routing.md` A37).
- **Rationale**:
  - Both `fava-router-outbox` (`crates/routers/outbox/src/lib.rs`) and `fava-router-fallback` (`crates/routers/fallback/src/lib.rs`) call `fava_routing::recipients`. Centralizing the rule in `fava-routing` guarantees both routers agree (Constitution Principle II: one owner per rule) and prevents `fava-router-fallback` from fanning out uncovered list `p` tags.
  - Using `10_000..=19_999` keeps one replaceable/list kind range across `fava-routing` and `fava-router-outbox::goes_to_indexers` (A13, A36).
  - Counting distinct valid `PublicKey::from_hex` entries ensures duplicate `p` tags for the same pubkey or malformed `p` tag values never falsely trigger the `>= 5` cutoff (A37).
  - Early exit once `recipients.len() > MAX_INBOX_RECIPIENTS` keeps `recipients(&event)` `O(1)` in memory and bounded time even for events with thousands of `p` tags.
- **Alternatives considered**:
  - Truncating to the first 4 recipients instead of returning empty on `>= 5`: rejected because the user explicitly ruled *"if >= 5 p-tags we dont route to the p-tagged people"*.
  - Accepting uppercase `"P"` on every kind: rejected because `"P"` has non-recipient meanings on other kinds (e.g., zap sender on `kind:9735`).
  - Filtering inside `fava-router-outbox` alone: rejected because `fava-router-fallback` would still treat all 500 `p` tags as uncovered recipients and send the publication to fallback relays.
