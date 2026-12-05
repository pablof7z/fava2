# Research & Design Decisions: EventBuilder Repost, NIP-22 Root Integrity, and Thread Helpers

## 1. Repost Ownership & Historical Provenance

- **User request**: Verified verbatim via `digdig` (`1153/transcript^6944`; [Explicit Requirements](../../docs/EXPLICIT_REQUIREMENTS.md#L2540-L2541); [Publications](../../docs/specs/publications.md#L634-L639)):
  > *"we also need support for stuff like EventBuilder.reply(some_other_event) which prepares either a nip-10 reply for kind:1 or nip-22 reply for non-kind:1 events. as well as EventBuilder::repost(some_other_event) which produces a kind:6 or kind:16 repost event"*
- **Previous code**: `c11cde96~1:crates/fava-publications/src/construction.rs` hosted `repost(&RepostTarget) -> Result<EventBuilder, ConstructionError>` (requiring a relay hint and a signed target, and skipping `content` on NIP-70 `["-"]`). That file was deleted in `c11cde96` (2026-10-13), and on 2026-10-27 the user placed semantic tagging and `EventBuilder::reply` directly on `EventBuilder` in `fava-event-builder` ([fava-event-builder](../../docs/specs/event-builder.md#L216-L221) A8).
- **Decision**: Place `EventBuilder::repost(target: &Event) -> Self` directly on `EventBuilder` in `fava-event-builder`, alongside `EventBuilder::reply(parent: &Event) -> Self`, with `KIND_REPOST` (`6`) and `KIND_GENERIC_REPOST` (`16`) in `fava-primitives/src/kind.rs` (matching `KIND_COMMENT` at `docs/specs/boundaries.md:1455-1458`).
- **Why infallible `-> Self` (no `RepostTarget` / `ConstructionError`)**:
  - Matches `EventBuilder::reply(&Event) -> Self` and `EventBuilder::tag_event(&Event) -> Self` (`EventBuilderExt::tag_event`) in `crates/fava-event-builder/src/lib.rs:397, 585, 730`.
  - Avoids inventing a second target wrapper type (`RepostTarget`) or error enum (`ConstructionError`), honoring Constitution Principles III and IV and `docs/specs/protocols.md`'s rule against wrapper boilerplate.
  - Serializing an `Event` via `serde_json::to_string` cannot fail (same guarantee `fava_primitives::compute_id` relies on at `crates/fava-primitives/src/lib.rs:119-120`).
  - When `target.sig.is_none()` (unsigned local event) or `target` carries a NIP-70 protected tag (`tag.kind() == "-"`), `content` is left `""` rather than failing or embedding an unsigned `"sig": null` JSON blob or leaking a protected event.

## 2. Avoiding `nmp-nip18`'s Three Bugs

The NMP audit (`docs/notes/nmp-audit/README.md` Plan `012` & Part 3 #10) verified three concrete defects in `nmp-nip18` that `EventBuilder::repost` avoids by composing `EventBuilder::tag_event(target)`:

1. **No forwarding of target's `p` tags**: `nmp-nip18` copied every `p` tag from the reposted event. `EventBuilder::tag_event(target)` emits only `["p", "<target.pubkey>"]`.
2. **Replaceable `a` tags included**: `nmp-nip18` only checked `is_addressable` (`30000..=39999`), dropping `a` tags for replaceable kinds (`0`, `3`, `10000..=19999`). `target.coordinate()` (`crates/fava-primitives/src/lib.rs:58-72`) covers both replaceable and addressable kinds uniformly.
3. **Valid 2-cell `a` tag**: `nmp-nip18` emitted a malformed 4-cell `a` tag. `Tag::coordinate(&coordinate, None)` inside `EventBuilderExt::tag_event` emits a valid 2-cell `["a", "<kind>:<pubkey>:<d>"]` (with empty relay hint omitted per `event-builder.md` A11).

Additionally, calling `tag_event` directly (never `reply_to_note` or `comment_on`) guarantees the **anti-threading** property: reposting a NIP-10 reply or a NIP-22 comment never copies thread root tags and never writes `"root"`/`"reply"` markers.

## 3. Tightening NIP-22 Root Propagation (`event-builder.md` A14)

- **Current bug**: `crates/fava-event-builder/src/lib.rs:446-456` collects every tag passing `root_scope_row` (`E`, `A`, `I`, `K`, `P`) and folds them through `tag_unless_referenced`, which deduplicates only identical `(kind, content)` pairs (`:490-494`). A malformed kind `1111` parent with two distinct `E` tags, two distinct `K` tags, or both `E` and `I` propagates every conflicting tag into the child comment.
- **Decision**: Filter the parent's readable root rows in parent order with one small state machine:
  - Track the root identity family established by the first readable `A`, `E`, or `I` tag:
    - `None` -> first readable `I` locks family to `External` (keeps that one `I`); first readable `A` or `E` locks family to `Nostr` (keeps at most one `A` and at most one `E`).
    - Subsequent tags conflicting with the locked family or repeating an already-kept `A`, `E`, or `I` are skipped.
  - Keep at most one readable `K` tag (the first).
  - Keep readable `P` tags deduplicated by canonical pubkey via `tag_unless_referenced` (unchanged from A14).
  - If no readable `A`, `E`, or `I` tag exists, the parent is treated as the root (unchanged from A14 and `reply_comment.feature:224-237`).
- **Rationale**: Preserves exact tag ordering and every valid NIP-22 scenario in `reply_comment.feature` (including an addressable `A` paired with a version `E`, or `P`/`A`/`K` in caller order), while preventing malformed parents from producing multi-root or multi-`K` children.

## 4. Public `ThreadTarget`, `thread_root`, `thread_parent`, and `reply_filter` Without Dependency Cycles

- **Dependency constraint verified**:
  - `fava` depends on `fava-event-builder` (`crates/fava/BUILD.bazel:137`).
  - `fava-event-builder` depends only on `fava-primitives`, `fava-nip19`, `serde`, `serde_json` (`crates/fava-event-builder/Cargo.toml:10-16`). It cannot depend on `fava`.
  - `fava-primitives` owns `FilterSnapshot` (`crates/fava-primitives/src/filter.rs:14`) and `SingleLetterTag` (`LOWERCASE_A`, `UPPERCASE_A`, `LOWERCASE_E`, `UPPERCASE_E` already exist at `crates/fava-primitives/src/tag.rs:29-32`).
  - `fava` owns reactive `Filter`, and `fava.subscribe(...)` / `fava.query(...)` take `impl Into<Vec<Filter>>` (`crates/fava/src/lib.rs:505, 516`), which currently has no `From<FilterSnapshot>` conversion (`rg` confirmed zero hits in `crates/fava/src/`).
- **Type simplification (2026-12-05 user review)**:
  - The initial draft proposed three types (`ThreadReference`, `ThreadRoot`, `ThreadParent`) where `ThreadRoot` and `ThreadParent` were identical structs and `author` / `kind` were duplicated across the inner enum, `Coordinate`, and outer structs.
  - On 2026-12-05 the user noted: *"thread parsing is useful; I'm surprise it requires so many different types and duplicated data; I leave it up to you to review if that makes sense or not."*
  - Replaced all three types with one single `enum ThreadTarget` (`Event { id, kind: Option<u16>, author, hint }`, `Coordinate { coordinate, id, hint }`, `External { id, kind: Option<String>, hint }`) plus `author()`, `hint()`, `event_id()`, `coordinate()` accessors, returned by two free functions `thread_root(&Event)` and `thread_parent(&Event)`. Zero duplicate structs, zero duplicate fields (`Coordinate` already owns `kind` and `public_key`; `External` has no Nostr author; `Event.kind` is `Option<u16>` matching `Event.kind` and `KIND_*` constants).
- **Decision**:
  1. Put `ThreadTarget`, `thread_root(&Event) -> Option<ThreadTarget>`, `thread_parent(&Event) -> Option<ThreadTarget>`, and `reply_filter(&Event) -> FilterSnapshot` in `fava-event-builder` (pure functions/types over `fava-primitives`, zero new dependencies).
  2. Refactor `EventBuilder::reply_to_note` and `EventBuilder::comment_on` to reuse the exact same NIP-10 and NIP-22 extraction helpers as `thread_root`/`thread_parent`, guaranteeing one source of truth for thread parsing.
  3. Add `impl From<FilterSnapshot> for Filter` in `crates/fava/src/filter.rs` (~25 LOC). (Rust's orphan rule E0117 prohibits `impl From<FilterSnapshot> for Vec<Filter>`, and `fava.md` A30 explicitly keeps `fava`'s `subscribe`/`query` signatures on `impl Into<Vec<Filter>>` with no extra filter types.)
- **Rationale**:
  - Pure callers and tests can inspect or match `reply_filter(&event)` directly via `fava_primitives::matches_filter`.
  - App callers pass `Filter::from(reply_filter(&event))` into `fava.subscribe(...).start()` or `fava.query(...).get()` with zero manual field copying and can chain `.limit(...)`/`.since(...)` on the resulting live `Filter`.
- **Reply filter exact tag choice**:
  - `target.kind == KIND_TEXT_NOTE` (`1`): `kinds: [1]`, `#e: [target.id]`. Matches NIP-10 direct replies and (when `target` is root) the whole NIP-10 thread.
  - `target.coordinate().is_some()` (replaceable/addressable, e.g., `30023` or `10002`): `kinds: [1111]`, `#A: [coordinate]`. Matches both direct comments and nested replies in the NIP-22 thread (`reply_comment.feature:18, 31, 76`).
  - `target.kind == KIND_COMMENT` (`1111`): `kinds: [1111]`, `#e: [target.id]`. Matches direct replies to that comment (`reply_comment.feature:78, 146`).
  - Any other regular/ephemeral kind (e.g., `1063`): `kinds: [1111]`, `#E: [target.id]`. Matches both direct comments and nested replies in the NIP-22 thread (`reply_comment.feature:43, 94`).

## 5. Why `content!` `nprofile` vs `npub` and A11 Relay Hints Stay Out of `012`

- **Phase 3 verification (`verify-4-protocols-e2e.md` §§2.2, 2.5)**:
  - `content!` emitting empty `nprofile` (`crates/fava-event-builder/src/lib.rs:167-173`) matches the user's 2026-10-27 prompt (`docs/specs/event-builder.md:67-69`) and `content_mentions.feature:3, 14, 44, 51, 59`, whereas `Nip19::encode_pubkey` emitting `npub` arrived 2026-10-28 (`docs/specs/nip19.md:78-83` A8). Reconciling that drift requires an owner call.
  - Furthermore, `Nip19::encode_event` (`crates/fava-nip19/src/lib.rs:152-155`, `nip19.md:68-71` A7) restricts `naddr` to `is_addressable` (`30000..=39999`), whereas `content!` (`crates/fava-event-builder/src/lib.rs:174-186`, `content_mentions.feature:22-29`) intentionally encodes replaceable kinds (`0`, `3`, `10000..=19999`) as `naddr`. Delegating `Target::Event` to `Nip19::encode_event` would silently break replaceable-kind mentions.
  - Empty relay hints (`""`) are recorded as agent assumption A11 (`docs/specs/event-builder.md:249-251`), while adding `EventWithRelays` awareness crosses the `fava-event-builder` -> `fava-event-model` crate boundary (`docs/specs/boundaries.md:1420`) and requires an explicit boundary ruling from the user.
- **Decision**: Keep both untouched in `012` and preserve the warning against delegating `Target::Event` to `Nip19::encode_event`.
