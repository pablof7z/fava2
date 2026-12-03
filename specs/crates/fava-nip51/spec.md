# Feature Specification: `fava-nip51`

**Feature Branch**: `bdd-pilot-fava-nip51`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-nip51`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus Claude session archive `9417d933-227f-4a70-a9e7-fac540112da7.jsonl` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-nip51` is the kind-agnostic NIP-51 list primitive that typed list crates (`fava-follows`, `fava-simple-groups`, `fava-blossom`, and future crates such as mutes or bookmarks) build on.

- **Owns**: Generic list semantics on top of `EventBuilder` (`EventBuilderExt`) for any event kind — public items in event tags, encrypted/private items in event content, synchronous data edits to both sections, and reading decrypted private items.
- **Does NOT own**:
  - Any specific list kind or domain concept (kind `10009` belongs to `fava-simple-groups`; kind `3` belongs to `fava-follows`; mutes, bookmarks, pins, follow sets belong to their own crates).
  - Decryption, encryption, or signer access (`fava` and `fava-signer` own NIP-04/NIP-44 crypto and the optional encryption store; `fava-event-builder` owns pending content encryption via `EventBuilderExt::encrypt` and `BuildError::Unencrypted`).
  - Querying, signing, publishing, or rebasing concurrent edits onto newer relay versions.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-12 08:45 | `digdig` `17599/transcript^8` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | Kind `10009` belongs to the NIP-29 crate, not a NIP-51 crate. |
| 2026-08-12 09:35 | `digdig` `17599/transcript^288` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | Reusable list primitive mixing public tags and encrypted content (`add`/`remove`); NIP-04/NIP-44 upgrade (later moved to `fava`/`fava-signer`); rebasing (later superseded 2026-09-04). |
| 2026-08-12 10:20 | `digdig` `17599/transcript^706` (`019ff524-d366-7402-9195-71d530f8ebb8`) | `nmp` | NIP-51 is a dumping ground of unrelated concepts; mutes, bookmarks, follow sets, pinned events must each be independent crates sharing only list semantics. |
| 2026-08-13 16:16 | `digdig` `17539/transcript^22858` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | A public/unencrypted edit on an event with encrypted content does not read the content; it just edits the tag. |
| 2026-08-14 07:02 | `digdig` `17748/transcript^2017` (`019ffd16-bba9-78e0-a3b3-3cca78affd60`) | `nmp` | Creating the first list when none exists starts from an empty event and adds items on top. |
| 2026-08-24 13:43 | `digdig` `1911/transcript^1587`, `^1595`, `^1637` (`01a03010-045c-7aeb-b3c1-9c0876893281`) | `fava-old` | Rejected moving kind `10009` to a NIP-51 crate ("NIP document numbering does not define crate boundaries"). Crate existence superseded 2026-11-02; kind-ownership rule still holds. |
| 2026-09-04 14:48 | `digdig` `1153/transcript^5617` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | **Supersedes 2026-08-12 rebasing**: construct edits on top of the best-known version at publish time; no automatic rebasing. |
| 2026-11-02 11:56 | `digdig` `48997/transcript^572` (`7d04c8c2-9847-46b1-ab8c-cb7172c43e75`) | `fava-new` | **Supersedes 2026-08-24 ban on crate name**: build kind-agnostic `fava-nip51` primitive on top of `EventBuilder` for any kind (e.g. `12345`), wrapped by typed list crates (`fava-simple-groups`, `fava-mutes`, etc.). |
| 2026-11-02 12:22–12:26 | `digdig` `48997/transcript^640`, `^668` | `fava-new` | Extend `EventBuilder` (`EventBuilderExt` trait) instead of `into_builder`; keep list semantics in `fava-nip51` rather than `EventBuilder`. (Async `List::finalize(signer)` superseded 2026-11-05/06.) |
| 2026-11-05 20:22–22:02 | Claude archive `9417d933` lines 516, 581, 608, 635 (`docs/EXPLICIT_REQUIREMENTS.md` L461–465) | `fava-new` | `fava.publish(list)` works without `fava` knowing about `List`; only lists whose encrypted part was modified require `.encrypt()` before finalizing. |
| 2026-11-06 09:50–11:03 | Claude archive `9417d933` lines 694, 729, 758, 981, 991, 1007, 1014 (`docs/EXPLICIT_REQUIREMENTS.md` L471–483) | `fava-new` | **Supersedes `PendingList` and `List`-owned decryption**: one `List` type; `add_private_item`/`remove_private_item` never decrypt (`List::from(&decrypted)` receives already-decrypted content); `EventBuilder` holds pending encrypted content and fails `finalize` until `.encrypt()` runs (and again after any later private edit). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-nip51/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Build and edit a public list of any kind (Priority: P1)

A caller constructs a new list of any arbitrary Nostr event kind from scratch or from an existing event, adds and removes public items as tags, uses standard `EventBuilder` (`EventBuilderExt`) setters, and finalizes it directly as an `EventBuilder` without any encryption step.

**Why this priority**: Public tag lists on arbitrary kinds are the foundational list primitive that every typed list crate (`fava-follows`, `fava-simple-groups`, `fava-blossom`) and ad-hoc consumer depends on.

**Independent Test**: Construct a `List::new().kind(12345)` with public items and `EventBuilder` setters, finalize it directly, and edit public items on an existing event while verifying tags, kind, and fresh metadata fields.

**Acceptance Scenarios** (`crates/fava-nip51/tests/features/public_lists.feature`):

1. **Given** an empty list, **When** its kind is set to `12345`, public items `["p", "{alice}"]` and `["t", "nostr"]` are added, and its creation time is set to `1000` via `EventBuilderExt`, **Then** converting the list to an `EventBuilder` and finalizing it for `alice` without encrypting produces an event of kind `12345`, creation time `1000`, empty content, and tags `["p", "{alice}"]` and `["t", "nostr"]`. *(Maps to `FR-001`, `FR-002`, `FR-003`)*
2. **Given** an existing event of kind `12345` by `alice` at creation time `1000` with tags `["d", "reading"]`, `["p", "{alice}"]`, and `["p", "{bob}"]`, **When** a list starts from that event, removes public item `["p", "{alice}"]`, adds public item `["p", "{carol}"]`, and finalizes for `alice`, **Then** the finalized event keeps kind `12345` and `["d", "reading"]`, has tags `["d", "reading"]`, `["p", "{bob}"]`, `["p", "{carol}"]`, and has a new id and creation time distinct from the original event. *(Maps to `FR-003`, `FR-008`)*

---

### User Story 2 - Public edits leave encrypted content untouched (Priority: P1)

A caller editing only public items on a list that carries encrypted content (whether the event was decrypted or not) does not decrypt, read, modify, or re-encrypt that content, and finalizes without calling `.encrypt(...)`.

**Why this priority**: Pablo explicitly ruled that unencrypted tag edits must never require decrypting or re-encrypting existing encrypted content, enabling offline and signer-free public edits.

**Independent Test**: Start a `List` from both an undecrypted event with opaque ciphertext and a decrypted event with ciphertext, apply only `add_item` / `remove_item`, and finalize without calling `.encrypt(...)`.

**Acceptance Scenarios** (`public_lists.feature` & `private_lists.feature`):

1. **Given** an existing undecrypted event of kind `10000` by `alice` with opaque content `"ciphertext-nip04?iv=abc"` and tag `["p", "{alice}"]`, **When** a list starts directly from that event, adds public item `["p", "{bob}"]`, removes public item `["p", "{alice}"]`, and finalizes for `alice` without encrypting, **Then** the finalized event has tag `["p", "{bob}"]` and preserves content `"ciphertext-nip04?iv=abc"` byte for byte. *(Maps to `FR-005`)*
2. **Given** an existing decrypted event of kind `10000` by `alice` with ciphertext `"sealed-nip04?iv=old"`, public tag `["p", "{alice}"]`, and decrypted private item `["p", "{bob}"]`, **When** a list starts from that decrypted event, adds public item `["p", "{carol}"]`, and finalizes for `alice` without encrypting, **Then** the finalized event has public tags `["p", "{alice}"]`, `["p", "{carol}"]` and preserves content `"sealed-nip04?iv=old"` byte for byte. *(Maps to `FR-005`)*

---

### User Story 3 - Mix public and private items with synchronous edits and an encryption gate (Priority: P1)

A caller mixes public items (tags) and private items (encrypted JSON tag array in content) on the same `List`, chains synchronous `add_private_item` / `remove_private_item` edits on a new or pre-decrypted event without decrypting inside `List`, is blocked from finalizing until `.encrypt(...)` runs (including after any further private edit), and reads private items back from the decrypted event.

**Why this priority**: Mixing public and encrypted list items while keeping decryption outside `List` and gating finalization through `EventBuilder`'s encryption state is the core NIP-51 capability Pablo designed on 2026-08-12 and 2026-11-06.

**Independent Test**: Create and edit lists with private items, assert `finalize` fails with `BuildError::Unencrypted` before `.encrypt(...)` and after post-encrypt edits, encrypt with a test `Encryptor`, finalize, and read private items back through `List::from(&decrypted).private_items()`.

**Acceptance Scenarios** (`crates/fava-nip51/tests/features/private_lists.feature`):

1. **Given** an empty list of kind `10000`, **When** public item `["p", "{alice}"]` and private item `["p", "{bob}"]` are added, **Then** finalizing for `alice` before encrypting fails as unencrypted; **When** the list is encrypted for `alice` and finalized for `alice`, **Then** the finalized event has public tag `["p", "{alice}"]`, encrypted content carrying `["p", "{bob}"]`, and reading the decrypted event returns private item `["p", "{bob}"]`. *(Maps to `FR-004`, `FR-006`, `FR-007`)*
2. **Given** an existing decrypted event of kind `10000` by `alice` with public tag `["p", "{alice}"]` and private items `["p", "{bob}"]` and `["p", "{carol}"]`, **When** a list starts from that decrypted event, removes private item `["p", "{bob}"]`, adds private item `["p", "{dave}"]`, encrypts for `alice`, and finalizes for `alice`, **Then** the finalized event keeps public tag `["p", "{alice}"]` and reading the decrypted event returns private items `["p", "{carol}"]` and `["p", "{dave}"]`. *(Maps to `FR-006`, `FR-007`, `FR-008`)*
3. **Given** an empty list of kind `10000`, **When** private item `["p", "{alice}"]` is added, the list is encrypted for `alice`, and private item `["p", "{bob}"]` is then added, **Then** finalizing for `alice` fails as unencrypted; **When** the list is encrypted again for `alice` and finalized for `alice`, **Then** reading the decrypted event returns private items `["p", "{alice}"]` and `["p", "{bob}"]`. *(Maps to `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Arbitrary kind, no kind ownership)**: `fava-nip51::List` MUST start from an empty list and operate on any caller-supplied event kind without owning or hardcoding any specific list kind.
  - Verbatim quotes:
    > "Obviously fava-nip51 should be able to operate on any given event kind in case I want to come up with a list using some random event kind for example
    > let event = fava_nip51::new().kind(12345).add_item(["p", \<pubkey>], false)
    > fava.publish(event)"
    *(2026-11-02 11:56 UTC, `digdig` `48997/transcript^572`, `docs/EXPLICIT_REQUIREMENTS.md` L428–432)*
    > "just an empty event (i.e. in the case of a .follow() it's just a new "add [ "p", .... ]" on top of an empty set)"
    *(2026-08-14 07:02 UTC, `digdig` `17748/transcript^2017`)*
    > "NIP-51, as it stands, is a dumping ground of completely unrealted concepts (mute list, followsets, bookmarks, pinned events) and all they have in common is that the semantics are the same. ALL those examples should be independent crates, whenever we want to support them, that provide that functionality like nmp-bookmarks, nmp-followset, nmp-mutes, etc, etc"
    *(2026-08-12 10:20 UTC, `digdig` `17599/transcript^706`)*

- **FR-002 (Extends `EventBuilder` via `EventBuilderExt` and converts to `EventBuilder`)**: `List` MUST expose `EventBuilder`'s setters and readers through `EventBuilderExt` and convert into an `EventBuilder` so `fava.publish(list)` accepts it without `fava` knowing about `List`.
  - Verbatim quotes:
    > "and yes, I would imagine this stuff to be built on top of event builder so it inherits all the properties like finalize and whatever else it needs; is that possible?"
    *(2026-11-02 11:56 UTC, `digdig` `48997/transcript^572`, `docs/EXPLICIT_REQUIREMENTS.md` L434)*
    > "\"give no way to read or remove its tags.\" .... just fucking add them to event builder, ffs
    > couldn't List inherit/extend EventBuilder, something like having its own finalize that does the relevant encryption if needed and then calls `super()` or something like that?"
    *(2026-11-02 12:22 UTC, `digdig` `48997/transcript^640`, confirmed `^668`: "I agree with all this")*
    > "I don't want fava.publish to explicitly require knowing about profile or followlist or anything based on event builder; how do we do this properly?"
    *(2026-11-05 20:22 UTC, Claude archive `9417d933` line 516)*
    > "fava.publish(mute_list) sounds like a good idea to me; any reason why its not?"
    *(2026-11-05 21:12 UTC, Claude archive `9417d933` line 581, `docs/EXPLICIT_REQUIREMENTS.md` L461)*

- **FR-003 (Public item add and remove in tags)**: `List` MUST support adding and removing public items (`add_item`, `remove_item`) in the event's tags while preserving unrelated tags.
  - Verbatim quotes:
    > "so maybe it would have something like fava_simple_groups::List::new() that would be built ontop of fava-nip51's primitive, so that not all lists need to implement the same things over and over like .add_item(\<tag>, encrypted: bool) .remove_item(\<tag>)."
    *(2026-11-02 11:56 UTC, `digdig` `48997/transcript^572`, `docs/EXPLICIT_REQUIREMENTS.md` L422)*
    > "list.add([ 'p', \<pubkey> ], encrypted=false); list.add([ 'p', \<pubkey2> ], encrypted=true); list.save()"
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*

- **FR-004 (Mixed public and private items in one list)**: `List` MUST support mixing public items (stored in `event.tags`) and private items (stored as an encrypted JSON array of tags in `event.content`), and reading back private items from a decrypted event.
  - Verbatim quotes:
    > "many 1xxxx events allow for using encrypted payloads, for example, keep my list of muted people in the encrypted content) and, importantly, mixing them  (i.e. I might have some encrypted muted people and some public muted people)."
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*
    > "and that way we add one pubkey to be muted to the public part, another to the encrypted part"
    *(2026-08-12 09:35 UTC, `digdig` `17599/transcript^288`)*

- **FR-005 (Public-only edits do not decrypt, alter, or re-encrypt content)**: Applying only public edits (`add_item`, `remove_item`) to an existing event — whether undecrypted or decrypted — MUST NOT read or decrypt its content, MUST preserve existing content byte for byte, and MUST finalize without calling `.encrypt(...)`.
  - Verbatim quotes:
    > "if the app says \"add this tag unecrypted\" we dont fucking need to read whats in the content; we just add the fucking tag and that's it"
    *(2026-08-13 16:16 UTC, `digdig` `17539/transcript^22858`)*
    > "perhaps for things that need encrypting we require using list.encrypt()? so like list.finalize() could check \"do I need to encrypt anything?\" so that only of if the encrypted part was modified of the event then we need to call upon list.encrypt()"
    *(2026-11-05 21:53 UTC, Claude archive `9417d933` line 608, `docs/EXPLICIT_REQUIREMENTS.md` L463)*

- **FR-006 (Synchronous private data edits on one `List` type without decrypting)**: `add_private_item` and `remove_private_item` MUST chain synchronously on `List` itself (with no separate pending-list type) and MUST NOT perform decryption; `List::from(&decrypted)` starts from already-decrypted content.
  - Verbatim quotes:
    > "yeah, the other option would be something like a chain like list.add_private_item(tag).remove_private_item(tag).... and that it must finish with .encrypt(signer)"
    *(2026-11-05 22:02 UTC, Claude archive `9417d933` line 635, `docs/EXPLICIT_REQUIREMENTS.md` L465)*
    > "whats a PendingList ?"
    > "can't we just do List::from(...).add_private_item(....).add_private_item(...).encrypt().await? without a new type?"
    *(2026-11-06 09:50 & 09:52 UTC, Claude archive `9417d933` lines 694 & 729)*
    > "btw, adding/removing shouldn't decrypt anything; the list that comes in from() should be assumed to have the decrypted content right away; not sure how, but it shouldn't be up to high level order components like List to own decrypting their underlying payload"
    *(2026-11-06 09:55 UTC, Claude archive `9417d933` line 758, `docs/EXPLICIT_REQUIREMENTS.md` L471)*

- **FR-007 (Finalization fails until pending private edits are encrypted, including after re-editing)**: Modifying private items MUST stage the updated JSON array of tags as pending encrypted content on the underlying `EventBuilder` so `finalize` fails with `BuildError::Unencrypted` until `.encrypt(...)` runs; encrypting resolves pending encryption, and any subsequent private edit MUST mark the list as requiring `.encrypt(...)` again before `finalize` succeeds.
  - Verbatim quotes:
    > "what if event builder supports encryption itself? ... that way List could just use this kind of thing internally too?
    > let list = List::new()
    > list.add_private_item([\"1\", \"2\"]) // sets list.content = event_builder.encrypt('content', '[[\"1\", \"2\"]]')
    > list.add_private_item([\"3\"]) // sets list.content= event_builder.encrypt('content', '[[\"1\", \"2\"], [\"3\"]]')
    > ...
    > event_builder.encrypt(signer).await? // sees that content is set to a to-be-encrypted value, encrypts it ...
    > list.add_private_item([\"4\"]) // sets list.content = event_builder.encrypt(\"[[\"1\", \"2\"], [\"3\"], [\"4\"]]\")
    > event_builder.finalize() // sees that content is set to a to-be-encrypted value, so it fails
    > event_builder.encrypt(signer).await? // encrypts and sets content"
    *(2026-11-06 10:56 UTC, Claude archive `9417d933` line 981, `docs/EXPLICIT_REQUIREMENTS.md` L479)*
    > "but fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?"
    *(2026-11-06 11:02 UTC, Claude archive `9417d933` line 1007, `docs/EXPLICIT_REQUIREMENTS.md` L481)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, Claude archive `9417d933` line 1014)*

- **FR-008 (Constructing from an existing event derives a new draft without rebasing)**: Constructing a `List` from an existing `Event` or `Decrypted` event MUST preserve its kind, tags, and content while leaving `id`, `pubkey`, `created_at`, and `sig` unset so finalizing builds a new event on top of that version.
  - Verbatim quotes:
    > "the replaceable updates thing is something that is ok to design now so we have the flexibility to make that happen at some point; but it's not something we need to support out of the gate -- we can just construct the event change on top of the best-known version at the time of publishing and hope for the best"
    *(2026-09-04 14:48 UTC, `digdig` `1153/transcript^5617`)*
    > "$event2 = EventBuilder::from($event1).add_tag([\"new-tag\"]).finalize(\<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same"
    *(2026-10-28, Claude session `db811207-3f40-4f03-ae87-698c2e5b1d16`, `docs/specs/event-builder.md` L99)*

### Key Entities

- **`List`**: Event draft wrapping `EventBuilder` plus known private rows (`Option<Vec<serde_json::Value>>`). Implements `EventBuilderExt`, `From<&Event>`, `From<Event>`, `From<&Decrypted>`, and `Into<EventBuilder>`.
- **Public item**: A `fava_primitives::Tag` stored in the event's `tags`.
- **Private item**: A `fava_primitives::Tag` stored as a JSON string array inside the event's encrypted `content` array.
- **`Decrypted`** (`fava-primitives`): Pairs an `Event` with its already-decrypted `plaintext` string, supplied by `fava.decrypt(&event)` outside `fava-nip51`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-nip51` or encoded in its BDD suite:

- **Kind-specific list ownership** (`10009`, `10000`, `3`, `10003`, `30000`, etc.): Rejected 2026-08-12 (`17599/transcript^8`, `^706`) and 2026-08-24 (`1911/transcript^1587`, `^1637`). Each concept lives in its own crate wrapping `fava-nip51::List`.
- **Automatic rebasing / replaying edits onto newer relay versions**: Requested 2026-08-12 (`17599/transcript^288`), explicitly deferred/superseded 2026-09-04 (`1153/transcript^5617`).
- **`list.reset()`**: Appeared only as illustrative pseudocode on 2026-08-12 (`17599/transcript^288`, "don't overfit to my pseudocode"); `List::new()` is the empty list.
- **`PendingList`, `List::finalize(signer)`, `List::encrypt(signer)`, `encrypted: bool` flag, async `private_items(&event, signer)`, `fava_nip51::Error`, and `fava-signer` dependency**: Superseded and deleted 2026-11-06 (`9417d933` lines 694–1014).
- **NIP-04 reading and NIP-44 re-encryption upgrade**: Requested by Pablo on 2026-08-12 (`17599/transcript^288`, narrowed 2026-08-13 `17539/transcript^22858`), but since 2026-11-06 this crypto lives in `fava` and `fava-signer` — `fava-nip51` has no crypto dependency. Cross-crate NIP-04 → NIP-44 upgrade belongs in `fava` / `fava-signer` specs and BDD, not `fava-nip51`.
- **Encrypting values inside individual tags**: Explicitly rejected as YAGNI on 2026-11-06 (`9417d933` line 991: "yeah, encrypting inside tags is probably yagni").

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-nip51/src/lib.rs` and are covered by unit tests (`crates/fava-nip51/src/tests.rs`), **not** by BDD, because they were proposed or extrapolated by agents rather than explicitly specified by Pablo:

1. **Private edit on an undecrypted event with non-empty content (`docs/specs/nip51.md` A6a)**:
   - *Current code*: `add_private_item` / `remove_private_item` on `List::from(&event)` with non-empty content calls `EventBuilderExt::refuse`, causing `finalize` to fail with `BuildError::Refused`.
   - *Provenance*: On 2026-08-13 (`17539/transcript^22858`), Pablo said *"if editing an event that has encrypted content and the app says 'add this encrypted tag to it' and the signer has no encryption support fucking obviously we can reject immediately"*. On 2026-11-06 (`9417d933` lines 1176–1206), an agent extrapolated that ruling to add `EventBuilderExt::refuse` + `BuildError::Refused` (surfacing at `finalize`, not immediately on `add_private_item` or `encrypt`) without Pablo replying or choosing between refusal vs immediate error.
   - *Open question for Pablo*: Should refusing private edits on an undecrypted event be promoted into `fava-nip51`'s BDD suite as user-expected behavior, or kept strictly as an internal unit test?
2. **Prefix-matching deduplication and bare-tag matching (`docs/specs/nip51.md` A3 & A12)**:
   - *Current code*: Two items match when one tag's slice starts with the other (`["p", alice]` matches `["p", alice, "wss://hint"]` in both directions), except a 1-element row such as `["p"]` matches only an identical `["p"]`. Adding a matching item is a no-op; removing deletes every matching item.
   - *Provenance*: Agent-designed in `docs/specs/nip51.md` A3 (and patched for bare `["p"]` during `fava-follows` migration in A12). Pablo did not author this matching rule.
3. **Malformed JSON inside decrypted content (`docs/specs/nip51.md` A5 & A9)**:
   - *Current code*: Non-array decrypted plaintext leaves `private_items()` as `None`; array entries that are not non-empty arrays of strings are skipped by `private_items()` and preserved on write.
   - *Provenance*: Agent-designed in `docs/specs/nip51.md` A5/A9 (consistent with Pablo's general "don't over-validate" philosophy, but never specified for NIP-51).
4. **Removing the last private item clears `content` to `""` (`docs/specs/nip51.md` A5 & A6)**:
   - *Current code*: Removing the last private item sets `content` to `""` (plain empty string, requiring no `.encrypt(...)`) rather than encrypting `"[]"`.
   - *Provenance*: Agent-chosen in `docs/specs/nip51.md` A5/A6; Pablo did not specify empty-list serialization (`""` vs encrypted `"[]"`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-008`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-nip51/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unit-test edge cases, or out-of-crate responsibilities.
- **SC-003**: `fava-nip51` retains zero dependencies on `fava`, `fava-signer`, or any domain-specific list crate, and owns zero hardcoded event kinds.
- **SC-004**: Both Cargo (`cargo test -p fava-nip51 --test bdd`, `cargo test -p fava-nip51`) and Bazel (`tools/bazelw test //crates/fava-nip51:bdd --nocache_test_results`, `fmt-check`, `clippy`) pass cleanly.
