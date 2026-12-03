# Feature Specification: `fava-event-builder`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-event-builder`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, raw Codex session archives `01a1780b-0cf6-7f11-89b2-565b3818b4dd` and `01a17d1b-6b6b-7a02-a43d-539c86cc34f3`, raw Claude session archives `db811207-3f40-4f03-ae87-698c2e5b1d16`, `7d04c8c2-9847-46b1-ab8c-cb7172c43e75`, `9417d933-227f-4a70-a9e7-fac540112da7`, and `2d8c4ab5-3119-4060-b120-6b5022b24451`, plus `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-event-builder` is the single event-construction DSL, JSON-draft boundary, semantic tagging helper, and pending-encryption gate that finalizes drafts into `fava-primitives::Event`.

- **Owns**:
  - `EventBuilder` drafts (empty, from a JSON object via `TryFrom<serde_json::Value>`, or derived from an existing `Event` via `From<&Event>` / `From<Event>`), output-only JSON serialization, and `finalize(&self, pubkey)` (filling unset author, current `created_at`, and canonical id via `fava-primitives::compute_id`, keeping any preset fields, and leaving `sig` unset unless explicitly provided).
  - The shared `EventBuilderExt` trait (all setters, `tags()`/`content()` readers, `retain_tags`, and `encrypt`) so wrapper types in other crates (`fava-nip51::List`, `fava-profile::Profile`, etc.) inherit every builder method automatically and convert into `Publishable`, plus inherent forwarding methods on `EventBuilder` so plain `EventBuilder` callers need no extra trait import.
  - Semantic event and pubkey tagging (`tag_pubkey`, `tag_event`), reply construction (`EventBuilder::reply` for NIP-10 kind `1` and NIP-22 non-kind-`1`), and template content mentions (`content!` producing `nostr:` URIs via `fava-nip19` plus `p`/`q` tags).
  - Pending content encryption (`Encrypted::to_self`, `Encrypted::to`, `Encryptor`, `EventBuilder::encrypt` / `EventBuilderExt::encrypt`, and `BuildError::Unencrypted` on `finalize`).
- **Does NOT own**:
  - Canonical id calculation, `Event`, or primitive Nostr types (`fava-primitives` owns them).
  - JSON text parsing (the caller parses JSON text and passes a `serde_json::Value` object to `EventBuilder::try_from`).
  - Signing, private keys, or any cipher implementation (`fava-signer` and `fava` own signing and NIP-04/NIP-44 crypto; `finalize` never signs).
  - NIP-51 list semantics, profile fields, NIP-29 group `h` tags/relays, routing, or publishing (`fava-nip51`, `fava-profile`, `fava-simple-groups`, `fava-routing`, `fava-publications`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-29 13:27 | `digdig` `11308/transcript^107` | `nmp` | Event tagging (`a`, `e`, author `p`, relay hints) is an `EventBuilder` primitive, not each app's job. |
| 2026-08-19 21:01 | Pi `01a0198b-ac01-7fa8-97ba-e365c60af4b0` (`docs/specs/boundaries.md` L357–375) | `nmp` | One way to construct events; illustrative `.content("hello {}", bob)` -> `nostr:nprofile1...` + `p` tag and `.tag(event)`. |
| 2026-08-29 18:33, 23:54 | `digdig` `1634/transcript^287`, `^2223` | `fava-old` | `EventBuilder::new()` must not pin an author at construction time. |
| 2026-09-04 21:19 | `digdig` `1153/transcript^6944` | `fava-new` | `EventBuilder::reply(event)` prepares NIP-10 (kind `1`) or NIP-22 (non-kind-`1`); `EventBuilder::repost(event)` produces kind `6` or `16` (**unbuilt gap**, tracked in `specs/012`). |
| 2026-10-25 20:54 | `digdig` `48301/transcript^201` | `fava-new` | `finalize(my_pubkey)` sets pubkey and computes id with no signature; signing is a separate explicit `.sign()` action; setter is `.created_at(<val>)`, not `.custom_created_at`. |
| 2026-10-26 12:21 | Codex `01a1780b-0cf6-7f11-89b2-565b3818b4dd` L128 (`docs/EXPLICIT_REQUIREMENTS.md` L266–281) | `fava-new` | Dedicated `fava-event-builder` crate; `finalize(pubkey)` fills `created_at` (unless set), `pubkey`, and `id`; JSON draft allows missing `kind` (fails `finalize`, stays editable, succeeds after `.kind(1)`). |
| 2026-10-26 20:32 | Codex `01a1780b-0cf6-7f11-89b2-565b3818b4dd` L380 (`docs/EXPLICIT_REQUIREMENTS.md` L288) | `fava-new` | `EventBuilder::from` (now `try_from`) receives a JSON object directly and must not parse JSON text. |
| 2026-10-27 11:25 | Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L12 (`docs/specs/event-builder.md` L43–49) | `fava-new` | User-directed execution of agent plan adding output-only JSON `Serialize` on drafts (expanded 2026-10-28 to all 7 event fields). |
| 2026-10-27 14:04, 18:25 | Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L2339, L2956 (`docs/EXPLICIT_REQUIREMENTS.md` L301–330) | `fava-new` | `tag_event`, `tag_pubkey`, no duplicate semantic tags (including after raw `p`), `EventBuilder::reply(event)` (NIP-10 / NIP-22), `content!` template macro with `{}` placeholders (`nprofile`/`naddr`/`nevent` + `p`/`q` tags), persisted as BDD. |
| 2026-10-28 10:33, 11:10 | Claude `db811207-3f40-4f03-ae87-698c2e5b1d16` L763, L889 (`docs/EXPLICIT_REQUIREMENTS.md` L340–347) | `fava-new` | Rust-idiomatic interfaces (`TryFrom<Value>`, `From<&Event>`); builder can set any event field (`id`, `pubkey`, `sig`) and `finalize` skips recomputing/overwriting preset fields; `EventBuilder::from(&event)` copies kind/tags/content and nulls `id`, `sig`, `pubkey`, `created_at`. |
| 2026-11-02 11:56–12:35 | Claude `7d04c8c2-9847-46b1-ab8c-cb7172c43e75` L608, L681, L711, L751 (`digdig` `48997/transcript^572, ^640, ^668`) | `fava-new` | Tag/content reads and tag removal on `EventBuilder`; shared `EventBuilderExt` trait so wrappers inherit setters while list semantics stay out; "Option B" plain readers (`tags()`, `content()`) and `add_tags` / `set_content`. |
| 2026-11-04 | `docs/specs/event-builder.md` L135–143 (`docs/specs/primitives.md` A21) | `fava-new` | Event kinds are plain numbers (`u16`), not wrapped in a `Kind` type. |
| 2026-11-05 14:32, 20:22 | Claude `9417d933-227f-4a70-a9e7-fac540112da7` L294, L516 | `fava-new` | Wrappers (`Profile`, `List`, etc.) inherit `EventBuilder` methods via `EventBuilderExt` and pass into `fava.publish` without `fava` knowing wrapper types. |
| 2026-11-06 10:56–11:03 | Claude `9417d933-227f-4a70-a9e7-fac540112da7` L981, L991, L1007, L1014 (`docs/EXPLICIT_REQUIREMENTS.md` L479–491) | `fava-new` | `EventBuilder` holds pending encrypted content; `finalize` fails until `.encrypt(&encryptor)` runs (and fails again after new pending content); `fava.publish` knows nothing of encryption; encrypting inside tags rejected as YAGNI. |
| 2026-11-09 07:53 | Claude `2d8c4ab5-3119-4060-b120-6b5022b24451` L536 (`docs/EXPLICIT_REQUIREMENTS.md` L3616) | `fava-new` | Group-specific extensions (`.simple_group(...)`) stay out of `EventBuilder`; `fava-simple-groups` adds `h` tags using `EventBuilder`. |
| 2026-12-04 | Current session (`docs/EXPLICIT_REQUIREMENTS.md`) | `fava2` | Rename `EventBuilderExt` (and `fava::Draft`) to `EventBuilderExt`, with inherent forwarding methods on `EventBuilder` so plain `EventBuilder` callers need no extra trait import. |

---

## User Scenarios & Testing *(mandatory)*

Every verified user-described behavior below is backed by executable Cucumber BDD scenarios under `crates/fava-event-builder/tests/features/*.feature`.

### User Story 1 - Construct, read, edit, and finalize drafts with plain numeric kinds (Priority: P1)

A caller starts an authorless draft via `EventBuilder::new()`, sets a plain numeric kind, content, tags, and optional `created_at`, reads or filters tags/content directly on `EventBuilder` or via `EventBuilderExt` on wrapper types, and calls `finalize(pubkey)` to produce an unsigned `Event` with computed `id`.

**Why this priority**: This is the foundational DSL every Nostr crate and app uses to assemble events without coupling construction to signing.

**Independent Test**: Build drafts via `EventBuilder::new()` and a wrapper implementing `EventBuilderExt`, read/filter tags and content, verify `finalize(pubkey)` fills unset `pubkey`/`created_at`/`id` with `sig == None` while honoring explicit `created_at`.

**Acceptance Scenarios** (`crates/fava-event-builder/tests/features/draft_lifecycle.feature`):

1. **Given** an empty draft, **When** kind `1000`, content `"hello world"`, and tag `["t", "nostr"]` are set without a creation time and finalized for `alice`, **Then** finalizing succeeds with kind `1000`, author `alice`, current creation time, computed `id`, and no signature (`sig == None`). *(Maps to `FR-001`, `FR-002`)*
2. **Given** an empty draft, **When** kind `1000` and creation time `10000` are set and finalized for `alice`, **Then** finalizing succeeds with creation time `10000`, author `alice`, computed `id`, and no signature. *(Maps to `FR-001`)*
3. **Given** an empty draft with content `"hello"` and tags `["t", "a"]`, `["t", "b"]`, `["d", "c"]`, **When** tags matching `t` = `"a"` are removed via `retain_tags`, **Then** `content()` reads `"hello"` and `tags()` returns `["t", "b"]`, `["d", "c"]`. *(Maps to `FR-007`)*
4. **Given** a wrapper type implementing `EventBuilderExt` and `Into<EventBuilder>`, **When** kind `1`, content `"from wrapper"`, and tag `["t", "nostr"]` are set on the wrapper and converted into `Publishable`, **Then** it produces `Publishable::Builder` whose finalized event for `alice` has kind `1`, content `"from wrapper"`, and tag `["t", "nostr"]`. *(Maps to `FR-007`)*

---

### User Story 2 - Load, edit, and show JSON drafts (Priority: P1)

A caller passes a JSON object directly to `EventBuilder::try_from` (without `fava-event-builder` parsing JSON text), inspects or edits a partial draft missing `kind` after `finalize` reports the missing `kind`, and serializes a draft to JSON showing all seven event fields with `null` for unset ones.

**Why this priority**: Lets apps accept arbitrary user-edited JSON event objects, diagnose missing `kind`, complete them via the DSL, and inspect drafts round-trip.

**Independent Test**: Pass valid objects (with and without `kind`), non-objects (string/array), and serialized drafts through `EventBuilder::try_from` and `serde_json::to_value`.

**Acceptance Scenarios** (`crates/fava-event-builder/tests/features/json_drafts.feature`):

1. **Given** a draft loaded from JSON object `{"content": "hello world", "created_at": 10000, "tags": [["hello"]]}`, **When** finalized for `alice`, **Then** finalizing fails with `MissingKind`; **When** kind `1` is set and finalized for `alice`, **Then** finalizing succeeds with kind `1`, content `"hello world"`, creation time `10000`, tag `["hello"]`, author `alice`, computed `id`, and no signature. *(Maps to `FR-003`)*
2. **Given** a non-object JSON value (a JSON text string `"{\"kind\":1}"` or a JSON array `[1, "hello"]`), **When** passed to `EventBuilder::try_from`, **Then** constructing the draft fails because `EventBuilder` receives a JSON object rather than parsing JSON text. *(Maps to `FR-003`)*
3. **Given** a draft with kind `1`, content `"hello world"`, tag `["t", "nostr"]`, and creation time `10000`, **When** serialized as JSON, **Then** it outputs all seven event fields (`id`, `pubkey`, `created_at`, `kind`, `tags`, `content`, `sig`) with `null` for unset fields, and reloading via `EventBuilder::try_from` finalizes to the exact same event. *(Maps to `FR-003`)*

---

### User Story 3 - Override any event field and derive drafts from existing events (Priority: P1)

A caller overrides any event field (`id`, `pubkey`, `sig`) via JSON or setters so `finalize` preserves preset fields verbatim (enabling tampered-event construction that fails `Event::verify`), or starts a fresh draft from an existing `Event` via `EventBuilder::from(&event)` that keeps `kind`, `tags`, and `content` while clearing `id`, `pubkey`, `created_at`, and `sig`.

**Why this priority**: Keeps all field editing inside `fava-event-builder` instead of exposing mutable event fields, and powers editing/re-publishing derived events across `fava-nip51`, `fava-profile`, and e2e tests.

**Independent Test**: Build drafts with preset `id`, `sig`, and `pubkey` and check `Event::verify()`, and derive a draft via `EventBuilder::from(&event)` with an added tag.

**Acceptance Scenarios** (`draft_lifecycle.feature` & `json_drafts.feature`):

1. **Given** a draft with kind `1` and preset all-zero `id` (via setter or JSON object), **When** finalized for `alice`, **Then** `finalize` keeps the preset `id` instead of recomputing it and `Event::verify()` fails with `Id`. *(Maps to `FR-004`)*
2. **Given** a draft with kind `1` and a preset `sig`, **When** finalized for `alice`, **Then** `finalize` computes `id`, keeps the preset `sig`, and `Event::verify()` fails with `Signature`. *(Maps to `FR-004`)*
3. **Given** a draft with kind `1` and preset `pubkey` `bob`, **When** finalized for `alice`, **Then** the finalized event keeps author `bob` and computes `id` over `bob`. *(Maps to `FR-004`)*
4. **Given** an existing event of kind `30023` by `bob` at creation time `10000` with content `"article"`, tag `["d", "intro"]`, and a preset signature, **When** a draft starts from that event via `EventBuilder::from(&event)`, appends `["t", "new-tag"]`, and finalizes for `alice`, **Then** the new event preserves kind `30023`, content `"article"`, and tags `["d", "intro"]`, `["t", "new-tag"]`, sets author `alice`, has a fresh `id` and `created_at`, and has no signature. *(Maps to `FR-005`)*

---

### User Story 4 - Pending content encryption gated at finalization (Priority: P1)

A caller sets content as pending encryption (`Encrypted::to_self` or `Encrypted::to(peer, plaintext)`), is blocked from finalizing with `BuildError::Unencrypted` until `EventBuilderExt::encrypt(&encryptor)` encrypts it (and blocked again if new pending content is set afterward), while plain drafts finalize without invoking any encryptor.

**Why this priority**: Keeps `fava.publish` unaware of encryption — publishing simply finalizes the draft and `EventBuilder` rejects unencrypted pending content — and lets `fava-nip51::List` reuse the same gate.

**Independent Test**: Attempt `finalize` before and after `EventBuilderExt::encrypt` with a deterministic test `Encryptor`, verifying `peer` routing (`None` vs `Some(bob)`), post-encrypt re-editing, and no-op on plain drafts.

**Acceptance Scenarios** (`crates/fava-event-builder/tests/features/pending_encryption.feature`):

1. **Given** a draft of kind `30078` with content `Encrypted::to_self("secret")`, **When** finalized before encrypting, **Then** finalizing fails with `BuildError::Unencrypted`; **When** encrypted with `alice`'s encryptor and finalized, **Then** the encryptor is called once with `peer = None` and the finalized event carries the ciphertext. *(Maps to `FR-006`)*
2. **Given** a draft of kind `4` with content `Encrypted::to(bob, "hi")`, **When** finalized before encrypting, **Then** finalizing fails with `BuildError::Unencrypted`; **When** encrypted with `alice`'s encryptor and finalized, **Then** the encryptor is called once with `peer = Some(bob)` and the finalized event carries the ciphertext. *(Maps to `FR-006`)*
3. **Given** a draft of kind `30078` with `Encrypted::to_self("first")` that has already been encrypted, **When** content is set again to `Encrypted::to_self("second")`, **Then** finalizing fails with `BuildError::Unencrypted`; **When** encrypted again and finalized, **Then** the finalized event carries the ciphertext for `"second"`. *(Maps to `FR-006`)*
4. **Given** a draft of kind `1` with plain content `"plain"`, **When** `EventBuilderExt::encrypt` is called and then finalized for `bob`, **Then** the encryptor is never called and the finalized event keeps content `"plain"` and author `bob`. *(Maps to `FR-006`)*

---

### User Story 5 - Semantic tagging, NIP-10/NIP-22 replies, and content mentions (Priority: P1)

A caller tags public keys and events without duplicating existing semantic tags, constructs NIP-10 kind `1` replies or NIP-22 kind `1111` comments via `EventBuilder::reply(&parent)`, and formats content mentions with `content!(...)` producing `nostr:` URIs plus `p` and `q` tags.

**Why this priority**: Pablo explicitly required tagging, replies, and `content!` mentions to be persisted as BDD of `fava-event-builder` so apps never hand-roll NIP-10, NIP-22, NIP-18 `q`, or NIP-27 tags.

**Independent Test**: Covered directly by the 5 pre-existing `.feature` files (`tag_pubkey.feature`, `tag_event.feature`, `reply_text_note.feature`, `reply_comment.feature`, `content_mentions.feature`).

**Acceptance Scenarios** (5 pre-existing `.feature` files — 58 scenarios passing):

- `tag_pubkey.feature` (8 scenarios): deduplicating `tag_pubkey`, no-op when raw `p` or JSON `p` already exists, verbatim preservation of raw `add_tags` and JSON duplicates. *(Maps to `FR-008`)*
- `tag_event.feature` (9 scenarios): `e` + author `p` for regular/ephemeral events, `a` + `e` + author `p` for replaceable/addressable (`3xxxx`) events, no duplicate tags across repeated calls or prior `tag_pubkey`/raw `e`. *(Maps to `FR-008`)*
- `reply_text_note.feature` (19 scenarios): `EventBuilder::reply` on kind `1` produces kind `1` with NIP-10 `root`/`reply` `e` tags and deduplicated `p` tags, editable afterwards. *(Maps to `FR-009`)*
- `reply_comment.feature` (15 scenarios): `EventBuilder::reply` on any non-kind-`1` produces kind `1111` with NIP-22 uppercase root scope and lowercase parent tags, editable afterwards. *(Maps to `FR-009`)*
- `content_mentions.feature` (7 scenarios): `content!` template macro with `{}` placeholders emits `nostr:nprofile1...` + `p`, `nostr:naddr1...` + `q` + `p`, and `nostr:nevent1...` + `q` + `p` without duplicating `p` tags. *(Maps to `FR-010`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Dedicated builder DSL, plain numeric `kind`, `created_at`, and `finalize`)**: `fava-event-builder` MUST own `EventBuilder::new()` (without pinning an author at construction), plain numeric `kind(u16)`, `.created_at(Timestamp)`, and `finalize(&self, pubkey)` which fills `created_at` (current time unless set via `.created_at()`), `pubkey`, and canonical `id` via `fava-primitives`.
  - Verbatim quotes:
    > "it should go to its own crate. fava-primitives owns making the id, fava-event-builder owns the DSL that finalizes into an event, something like
    >
    > let event_builder = EventBuilder::new()
    >   .kind(1000)
    >   .a_bunch_of_dsl_things()
    >
    > let event = event_builder.finalize(pubkey) => sets created_at (unless it was already provided via .created_at() DSL), pubkey and calls something to calculate the id of the event."
    *(2026-10-26 12:21 UTC, Codex `01a1780b-0cf6-7f11-89b2-565b3818b4dd` L128, `docs/EXPLICIT_REQUIREMENTS.md` L266–272)*
    > "of course eventbuilder shouldn't pin any fucking author on new()"
    *(2026-08-29 18:33 UTC, `digdig` `1634/transcript^287`)*
    > "also, don't call it \".custom_created_at\" -- just .created_at(\<val>)"
    *(2026-10-25 20:54 UTC, `digdig` `48301/transcript^201`)*
    > "no, I don't like it; is_*() functions should just be helpers or something; I dont want to fucking have to wrap simple numbers for no reason. and TEXT_NOTE and shit like that could just be constants like const KIND_TEXT_NOTE = 1...."
    *(2026-11-04, `docs/specs/event-builder.md` L137)*

- **FR-002 (Finalization never signs)**: `EventBuilder::finalize` MUST produce an unsigned `Event` (`sig == None` unless explicitly set on the draft); signing belongs to a separate `.sign()` owner outside `fava-event-builder`.
  - Verbatim quote:
    > "setting pubkey, computing id makes sense; signing because of .finalize() doesn't -- signing should be an explicit .sign() action imo and event builder shouldn't be involved imo; it should be fava.sign(raw_event) and ue the raw_event.pubkey to get the fava signer that should sign that event?
    >
    > let eb = EventBuilder::new(Kind::TextNote)
    > let raw_event = eb.finalize(my_pubkey)
    > raw_event.sig -> no signature yet
    > fava.sign(raw_event)"
    *(2026-10-25 20:54 UTC, `digdig` `48301/transcript^201`, `docs/EXPLICIT_REQUIREMENTS.md` L20)*

- **FR-003 (JSON object input, missing-kind recovery, and output serialization)**: `EventBuilder::try_from` MUST accept a JSON object (`serde_json::Value` map) without parsing JSON text; a missing `kind` MUST be accepted in the draft, fail `finalize` with `BuildError::MissingKind` while leaving the draft editable, and succeed after `kind(...)` is set. Drafts MUST serialize as JSON objects showing all seven event fields with unset fields as `null`, round-tripping through `try_from`.
  - Verbatim quotes:
    > "also should be possible to do let event_builder = EventBuilder::from(\<some-random-json>) ...
    > let event_builder = EventBuilder::from({ content: 'hello world', created_at: 10000, tags: [ [ \"hello\" ] ] })
    > event_builder.finalize(\<my-pubkey>) // this would fail saying that the event_builder doesn't have a required `kind`
    > event_builder.kind(1)
    > event_builder.finalize(pubkey) // this would set the pubkey and id"
    *(2026-10-26 12:21 UTC, Codex `01a1780b-0cf6-7f11-89b2-565b3818b4dd` L128, `docs/EXPLICIT_REQUIREMENTS.md` L274–279)*
    > "EventBuilder::from shouldn't parse the json; it should just receive a json object -- is that possible in rust?"
    *(2026-10-26 20:32 UTC, Codex `01a1780b-0cf6-7f11-89b2-565b3818b4dd` L380, `docs/EXPLICIT_REQUIREMENTS.md` L288)*
    > "yes, switch interfaces to whatever is rust-idiomatic"
    *(2026-10-28 10:33 UTC, Claude `db811207-3f40-4f03-ae87-698c2e5b1d16` L763)*
    > "A previous agent produced the plan below to accomplish the user's task. Implement the plan in a fresh context."
    *(2026-10-27 11:25 UTC, Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L12, directing output-only `Serialize`)*

- **FR-004 (Preset event fields kept on `finalize`)**: `EventBuilder` MUST allow setting any event field (`id`, `pubkey`, `sig`, `created_at`, `kind`, `tags`, `content`) via JSON object or setters, and `finalize` MUST keep preset fields instead of overwriting or recomputing them (so preset wrong `id` or `sig` produces events that fail `Event::verify()`).
  - Verbatim quote:
    > "2. editing an event's public fields; let's keep that to event builder; let's just make it possible for event builder to set any field, including id, sig, etc, so I can do:
    > $event = EventBuilder::from({ id: 'invalid-id', kind: 1 }).finalize(\<pubkey>) -- since id is already set we skip it instead of computing the right id?
    > $event.verify() // would be false"
    *(2026-10-28 11:10 UTC, Claude `db811207-3f40-4f03-ae87-698c2e5b1d16` L889, `docs/EXPLICIT_REQUIREMENTS.md` L340–342)*

- **FR-005 (Derive a new draft from an existing `Event`)**: `EventBuilder::from(&event)` MUST copy the existing event's `kind`, `tags`, and `content` while leaving `id`, `sig`, `pubkey`, and `created_at` unset so finalizing creates a new event on top of the original.
  - Verbatim quote:
    > "we should also make it possible for event builder to start from an existing event like:
    >
    > $event1 = \<some way in which I get an event that came from a subscription>
    > $event2 = EventBuilder::from($event1).add_tag([\"new-tag\"]).finalize(\<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same; the finalized version would be a copy of the original event, adding the \"new-tag\" tag, etc"
    *(2026-10-28 11:10 UTC, Claude `db811207-3f40-4f03-ae87-698c2e5b1d16` L889, `docs/EXPLICIT_REQUIREMENTS.md` L344–347)*

- **FR-006 (Pending content encryption and `finalize` gate)**: `EventBuilder` MUST support content pending encryption (`Encrypted::to_self`, `Encrypted::to`); `finalize` MUST fail with `BuildError::Unencrypted` while pending content is unencrypted (so `fava.publish` needs no knowledge of encryption), `EventBuilderExt::encrypt(&encryptor)` MUST encrypt pending content so `finalize` succeeds (and be a no-op when nothing is pending), and setting new pending content afterward MUST cause `finalize` to fail again until `encrypt` runs again.
  - Verbatim quotes:
    > "what if event builder supports encryption itself? ...
    > event_builder.finalize() // doesnt work because something wants to be encrypted but encrypt() wasnt used)
    > event_builder.encrypt(signer).await? ...
    > list.add_private_item([\"4\"]) ...
    > event_builder.finalize() // sees that content is set to a to-be-encrypted value, so it fails
    > event_builder.encrypt(signer).await? // encrypts and sets content"
    *(2026-11-06 10:56 UTC, Claude `9417d933-227f-4a70-a9e7-fac540112da7` L981, `docs/EXPLICIT_REQUIREMENTS.md` L479)*
    > "but fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?"
    *(2026-11-06 11:02 UTC, Claude `9417d933-227f-4a70-a9e7-fac540112da7` L1007, `docs/EXPLICIT_REQUIREMENTS.md` L481)*
    > "ok, go ahead"
    *(2026-11-06 11:03 UTC, Claude `9417d933-227f-4a70-a9e7-fac540112da7` L1014)*

- **FR-007 (Tag/content reads, tag removal, and `EventBuilderExt` trait inheritance)**: `fava-event-builder` MUST provide plain-named `tags()` and `content()` readers, `add_tags` / `set_content` setters, and tag removal (`retain_tags`) on the shared `EventBuilderExt` trait so wrapper types (`List`, `Profile`, etc.) automatically inherit builder methods and convert into `Publishable` without `fava.publish` knowing wrapper types.
  - Verbatim quotes:
    > "\"give no way to read or remove its tags.\" .... just fucking add them to event builder, ffs"
    *(2026-11-02 12:22 UTC, Claude `7d04c8c2-9847-46b1-ab8c-cb7172c43e75` L681, `digdig` `48997/transcript^640`; agreed L711: "I agree with all this")*
    > "I prefer option B"
    *(2026-11-02 12:35 UTC, Claude `7d04c8c2-9847-46b1-ab8c-cb7172c43e75` L751, choosing plain `tags()`/`content()` readers and `add_tags`)*
    > "can't it like inherit from EventBuilder so that if a new method is added to it `Profile` automatically gets it?"
    *(2026-11-05 14:32 UTC, Claude `9417d933-227f-4a70-a9e7-fac540112da7` L294)*
    > "I don't want fava.publish to explicitly require knowing about profile or followlist or anything based on event builder; how do we do this properly?"
    *(2026-11-05 20:22 UTC, Claude `9417d933-227f-4a70-a9e7-fac540112da7` L516)*

- **FR-008 (Semantic `tag_event` and `tag_pubkey` without duplicates)**: `tag_event(&event)` MUST add `e` and author `p` tags (and `a` when replaceable/addressable, such as `3xxxx`), and `tag_pubkey(pubkey)` MUST add a `p` tag; neither may duplicate a tag already referenced in the draft (including one added via raw `tag(["p", ...])`).
  - Verbatim quotes:
    > "add support on event builder to tag events and pubkeys correctly; should follow nip-10 tagging
    > * 3xxxx events should get a and e tags
    > * events should p-tag the author of the event they are tagging
    > * we shouldn't duplicate the same tag
    > event.tag_event(alices_event) // adds e and p tag, if its replaceable also adds a
    > event.tag_pubkey(alice) // alice was already p-tagged before, we don't duplicate it
    > or event.tag([\"p\", \"alice\"])
    > event.tag_pubkey(alice) // only one p-tag, tag_pubkey works but is essentially a noop"
    *(2026-10-27 14:04 UTC, Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L2339, `docs/EXPLICIT_REQUIREMENTS.md` L301–310)*

- **FR-009 (Reply constructor for NIP-10 and NIP-22)**: `EventBuilder::reply(&event)` MUST construct a NIP-10 reply (kind `1`) when the parent is kind `1`, and a NIP-22 comment (kind `1111`) when the parent is any other kind.
  - Verbatim quotes:
    > "we also need support for stuff like EventBuilder.reply(some_other_event) which prepares either a nip-10 reply for kind:1 or nip-22 reply for non-kind:1 events."
    *(2026-09-04 21:19 UTC, `digdig` `1153/transcript^6944`)*
    > "we also want EventBuilder::reply(event) which should do proper tagging, including support for nip22 when the base event is a non-kind-1"
    *(2026-10-27 14:04 UTC, Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L2339, `docs/EXPLICIT_REQUIREMENTS.md` L312)*

- **FR-010 (Template `content!` mentions with `nostr:` URIs and `p`/`q` tags)**: `content!` MUST take a template literal with `{}` placeholders for `PublicKey` and `&Event` mentions, format them as `nostr:nprofile1...`, `nostr:naddr1...`, and `nostr:nevent1...`, and add the corresponding `p` and `q` tags without duplicating tags already referenced.
  - Verbatim quotes:
    > "we also want event.content(\"hello %, checkout this article! %s and this nice event %s\", alice, article, event)
    > which would set the content appropriately, something like \"hello nostr:nprofile1...., checkout this article! nostr:naddr1.... and this nice event nostr:nevent1...\" and set the tagging accordingly like tagging alice, tagging the author of article and of event, \"q\" tagging for the article as well as \"q\" tagging the event -- read NIPs to make sure we have these tagging and structures correct according to the specs
    > [all these things about event builder's tagging should be persisted as BDD of the event builder crate]"
    *(2026-10-27 14:04 UTC, Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L2339, `docs/EXPLICIT_REQUIREMENTS.md` L314–318)*
    > "Template macro with `{}` placeholders (Recommended)"
    *(2026-10-27 18:25 UTC, Codex `01a17d1b-6b6b-7a02-a43d-539c86cc34f3` L2956, `docs/EXPLICIT_REQUIREMENTS.md` L329)*

- **FR-011 (Unbuilt — Repost constructor)**: `EventBuilder::repost(&event)` MUST produce a kind `6` (for kind `1`) or kind `16` (for other kinds) NIP-18 repost draft. *(Not yet implemented in `crates/fava-event-builder/src/lib.rs`; tracked under Unbuilt Gaps below and already planned in `specs/012-event-builder-repost-and-threads/spec.md`.)*
  - Verbatim quote:
    > "as well as EventBuilder::repost(some_other_event) which produces a kind:6 or kind:16 repost event"
    *(2026-09-04 21:19 UTC, `digdig` `1153/transcript^6944`)*

### Key Entities

- **`EventBuilder`**: Mutable/chained event draft holding `id`, `pubkey`, `created_at`, `kind`, `tags`, `content`, `sig`, and pending `Encrypted` content. Provides all builder setters, readers, and `encrypt` inherently (so plain callers need no trait import) and implements `EventBuilderExt`, `Serialize`, `TryFrom<serde_json::Value>`, `From<&Event>`, `From<Event>`.
- **`EventBuilderExt`**: Shared trait providing all builder setters, `tags()`, `content()`, `retain_tags`, and `encrypt` over `EventBuilder` and any wrapper type.
- **`Content` & `Mention`**: Value passed to `EventBuilder::set_content` / `EventBuilderExt::set_content` — plain text, `content!` mention output (text + `p`/`q` tags), or pending `Encrypted` content.
- **`Encrypted` & `Encryptor`**: Pending plaintext + target (`to_self` / `to(peer, ...)`) and the async encryption trait implemented by `fava::Fava` and `Arc<dyn Signer>`.
- **`Publishable`**: Enum (`Builder(EventBuilder)` | `Event(Arc<Event>)`) accepting any `T: EventBuilderExt + Into<EventBuilder>`, `Event`, or `Arc<Event>`.
- **`BuildError`**: Finalization failure reason (`MissingKind`, `Unencrypted`, and agent-added `Refused`).

---

## Audit of Existing & Added `.feature` Files

### Pre-Existing 5 `.feature` Files (58 scenarios — all kept passing)

1. `tag_pubkey.feature` (8 scenarios): Covers `FR-008` (`tag_pubkey` dedup, raw/JSON verbatim duplicates). Scenarios for exact case distinction (`P` vs `p`) and preserving an existing `p` tag's relay hint reflect agent design `docs/specs/event-builder.md` A9.
2. `tag_event.feature` (9 scenarios): Covers `FR-008` (regular, replaceable, addressable, ephemeral `a`/`e`/`p` tagging and dedup). Empty relay-hint slot `""` in 4-slot `e` reflects agent design A11 (automatic relay hints remain an unbuilt gap).
3. `reply_text_note.feature` (19 scenarios): Covers `FR-009` NIP-10 replies. Malformed-input hardening (bare `["e"]`, invalid pubkeys/ids skipped, uppercase hex canonicalization, unmarked 4th-slot pubkey fallback) reflects agent readings where NIP-10 is silent (A13).
4. `reply_comment.feature` (15 scenarios): Covers `FR-009` NIP-22 comments. Single-`A`-without-`E` root scope and malformed-row canonicalization reflect agent readings where NIP-22 is silent (A14).
5. `content_mentions.feature` (7 scenarios): Covers `FR-010` (`content!` macro). Explicit index argument-order (`{1} then {0}`), `{{}}` escaping, and >255-byte `d`-tag error preservation reflect agent details (A15).

### Newly Added 3 `.feature` Files (16 scenarios — closing user-authored BDD gaps)

6. `draft_lifecycle.feature` (8 scenarios): Covers `FR-001`, `FR-002`, `FR-004`, `FR-005`, `FR-007` — `new()` with plain numeric kind and default/explicit `created_at` (unsigned), `tags()`/`content()`/`retain_tags`, wrapper `EventBuilderExt` inheritance + `Publishable`, preset `id`/`sig`/`pubkey` kept on `finalize` (failing `Event::verify`), and `EventBuilder::from(&event)`.
7. `json_drafts.feature` (4 scenarios): Covers `FR-003`, `FR-004` — partial JSON object without `kind` failing `MissingKind` then finalizing after `.kind(1)`, JSON preset wrong `id` failing `Event::verify`, rejecting non-object JSON (text string and array), and 7-field output `Serialize` round-trip through `try_from`.
8. `pending_encryption.feature` (4 scenarios): Covers `FR-006` — `Encrypted::to_self` and `Encrypted::to(peer, ...)` blocking `finalize` with `BuildError::Unencrypted` until `EventBuilderExt::encrypt(&encryptor)`, re-blocking `finalize` after setting new pending content post-encrypt, and plain drafts bypassing the encryptor.

---

## Explicitly Excluded & Superseded

- **Encrypting values inside individual tags**: Rejected by Pablo on 2026-11-06 (`9417d933` L991: *"yeah, encrypting inside tags is probably yagni"*).
- **JSON text parsing inside `EventBuilder`**: Rejected by Pablo on 2026-10-26 (`01a1780b` L380: *"EventBuilder::from shouldn't parse the json; it should just receive a json object"*).
- **Signing inside `EventBuilder::finalize`**: Rejected by Pablo on 2026-10-25 (`48301/transcript^201`).
- **Author pinned in `EventBuilder::new()`**: Rejected by Pablo on 2026-08-29 (`1634/transcript^287`).
- **`.custom_created_at(...)`**: Replaced by `.created_at(...)` on 2026-10-25 (`48301/transcript^201`).
- **`Kind` newtype wrapper**: Replaced by plain `u16` on 2026-11-04 (`docs/specs/primitives.md` A21).
- **`.simple_group(...)` and relay-hint extensions on `EventBuilder`**: Superseded on 2026-11-09 (`2d8c4ab5` L536); `fava-simple-groups` owns group `h` tagging and publishing.
- **NIP-51 list semantics inside `EventBuilder`**: Kept in `fava-nip51` (2026-11-02 `7d04c8c2` L711).

---

## Underdefined / Agent-Chosen Details *(Not Added to New BDD)*

These behaviors exist in `crates/fava-event-builder/src/lib.rs` and unit tests (`src/tests.rs`), not in newly added BDD scenarios, because they were designed by agents rather than specified by Pablo:

1. **`EventBuilderExt::refuse` and `BuildError::Refused`** (`src/lib.rs` L505–507, L558–561, L807): Added by an agent on 2026-11-06 (`9417d933` L1176–1206) for `fava-nip51` undecrypted private edits without Pablo replying or choosing refusal-at-finalize over an immediate error.
2. **`EventBuilderExt::encrypt` overwriting a preset `pubkey`** (`docs/specs/event-builder.md` A26, `src/lib.rs` L696): Agent design ("reviewed by Opus") so an encrypted event's author matches the encrypting key; not explicitly specified by Pablo.
3. **`content()` and `Serialize` returning `""` while pending encryption** (A26, `src/tests.rs` L256): Agent design to avoid leaking plaintext before encryption.
4. **Error precedence `MissingKind` -> `Refused` -> `Unencrypted`** (A26, `src/lib.rs` L504–510): Agent-chosen check ordering in `finalize`.
5. **Plain `set_content("plain")` clearing pending `Encrypted`** (A26, `src/tests.rs` L300–306): Agent-chosen reset rule.
6. **JSON `"invalid-id"` rejected at `try_from` rather than stored** (A20, `src/tests.rs` L21–23): Pablo wrote `{ id: 'invalid-id', kind: 1 }` illustratively; agent kept `EventId` as strict 32-byte hex so tampered-id drafts use a wrong 64-hex id.
7. **Agent-extrapolated edge cases already present in the 5 pre-existing `.feature` files**: Case-sensitive `P` vs `p` and relay-hint retention (`tag_pubkey.feature`, A9); malformed/uppercase tag filtering and canonicalization (`reply_text_note.feature`, A13; `reply_comment.feature`, A14); explicit-index argument ordering and `{{}}` escaping (`content_mentions.feature`, A15). Kept passing untouched.

---

## Unbuilt Gaps & Cross-Crate Contradictions

1. **Missing `EventBuilder::repost(&Event)` (`FR-011`)**: Explicitly requested by Pablo on 2026-09-04 (`1153/transcript^6944`), deleted when `fava-publications`'s construction module was removed, still absent from `crates/fava-event-builder/src/lib.rs`. Already planned in `specs/012-event-builder-repost-and-threads/spec.md`.
2. **Automatic relay hints on `tag_event`, `reply`, `content!`**: Requested by Pablo on 2026-07-29 (`11308/transcript^107`) and 2026-08-19 (`01a0198b`), currently written as `""` (or omitted on `a`) because `fava-event-builder` accepts `&Event` rather than `EventWithRelays` (`docs/specs/event-builder.md` A11; open in `specs/012`).
3. **Contradictory NIP-22 root propagation on malformed kind `1111` parents**: `comment_on` currently copies every distinct readable `E`, `A`, `I`, and `K` row from a malformed parent, propagating conflicting root scopes into child comments. Tracked for fix in `specs/012-event-builder-repost-and-threads/spec.md`.
4. **Cross-crate NIP-19 drift (`content!` vs `fava-nip19` A8)**: `content!` encodes a bare `PublicKey` as `nostr:nprofile1...` (matching Pablo's 2026-10-27 example) and replaceable events (`0`, `3`, `10000..=19999`) as `naddr`, whereas `fava-nip19` A8 uses `npub` for bare keys and `naddr` only for `30000..=39999` (flagged in `specs/012`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of built, verified user-described requirements (`FR-001` through `FR-010`) are covered by passing, unskipped executable Cucumber BDD scenarios across `crates/fava-event-builder/tests/features/*.feature` (`fail_on_skipped()` enabled), with `FR-011` (`repost`) tracked explicitly as an unbuilt gap.
- **SC-002**: All 5 pre-existing `.feature` files (58 scenarios) and all 3 newly added `.feature` files (16 scenarios) pass cleanly via `cargo test -p fava-event-builder --test bdd` (74 scenarios total).
- **SC-003**: No newly added BDD scenario encodes agent-invented requirements (`EventBuilderExt::refuse`, preset-pubkey overwrite on `encrypt`, etc.) or out-of-crate responsibilities.
- **SC-004**: `fava-event-builder` retains dependencies only on `fava-primitives` and `fava-nip19` among workspace crates, with zero signing, cipher, routing, or publishing dependencies.
