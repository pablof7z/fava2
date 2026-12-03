# Feature Specification: `fava-profile`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-profile`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus Claude session archive `9417d933-227f-4a70-a9e7-fac540112da7.jsonl` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-profile` owns NIP-01 kind `0` profile metadata: reading fields, resolving the display name to show, editing a profile draft on top of `fava-event-builder`, and loading a pubkey's live kind `0` profile through `fava`.

- **Owns**:
  - `Profile`, a kind `0` event draft wrapping `EventBuilder` and implementing `EventBuilderExt` (`From<&Event>`, `From<Event>`, `Into<EventBuilder>`).
  - Named NIP field readers/setters (`name`, `display_name`, `about`, `picture`, `banner`, `website`, `nip05`, `lud16`), generic `get`/`set`, NIP-05 bare-domain normalization (`f7z.io` -> `_@f7z.io`), dual encoding (JSON-stringified `Event::content` and per-field tags per `nostr-protocol/nips#1770`), and tolerant decoding that preserves unknown keys and tags across edits.
  - `Profile::name_to_show()` (`display_name` fallback to `name`, returning `None` when neither has text).
  - `FavaProfile::profile(&self, key)` (`fava.profile(pubkey) -> LatestQuery<Profile>`), lazy demand-driven loading of a pubkey's newest kind `0` over `fava`'s routers (call `.start().live()` for `Live<Option<Profile>>`).
  - `profile_for_edit(&fava, key)` (establishing a base draft for `/profile` editing without treating unresolved routing as an empty profile).
- **Does NOT own**:
  - Signing, author selection, publishing, or rebasing concurrent kind `0` edits (`fava`, `fava-signer`, `fava-publications`).
  - Relay selection, outbox routing, or indexer policy (`fava-routing`, `fava-router-outbox`; `fava-profile` names no relay).
  - Pubkey shortening, fallback placeholders (such as shortened `npub`), or loading spinners (presentation/app layer).
  - Background or event-triggered kind `0` prefetching (UI/presentation declares demand via `fava.profile(pubkey)`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-05-25 10:21–10:32 | `digdig` `9306/transcript^0`, `^2` (`86221d39-67d3-484d-8979-b91cf75a5a72`) | `nmp` | Presentation layer declares demand ("hey, I want to render the name of the user, give me the name") to trigger kind `0` loading; tokenizers/events do not. |
| 2026-05-25 10:54 | `digdig` `9306/transcript^5`, `^11` (`86221d39-67d3-484d-8979-b91cf75a5a72`) | `nmp` | Pubkey shortening (`shortNpub`, etc.) is strictly the app's presentation call, never the library's. |
| 2026-05-25 14:55 | `digdig` `8274/transcript^19` (`53838558-81bd-433d-a46d-d117ecebb361`) | `nmp` | Bare NIP-05 domain `"f7z.io"` translates to `"_@f7z.io"` (and renders nicely in UI). |
| 2026-05-25 17:08–18:38 | `digdig` `8274/transcript^30`, `^31` (`53838558-81bd-433d-a46d-d117ecebb361`) | `nmp` | Never show a loading spinner; start best-effort and react when kind `0` arrives; loading kind `0` MUST work even with no user logged in. |
| 2026-05-28 08:12 | `digdig` `10984/transcript^1` (`d98be997-81df-4738-8846-8323d40ab9ff`) | `nmp` | Reactivity is driven by the UI asking for a pubkey's kind `0`; no fake placeholder text like `"Resolved Profile"`. |
| 2026-05-30 08:19 | `digdig` `8752/transcript^18` (`6a951af3-7b08-4d8d-adfd-361609270d50`) | `nmp` | No event ever triggers the kernel to request the author's kind `0`; always presentation-driven. |
| 2026-08-24 22:30 & 2026-08-25 15:54 | `digdig` `1911/transcript^2696`, `^4686` (`01a03010-045c-7aeb-b3c1-9c0876893281`) | `fava-old` | Any crate mutating an event MUST leave unknown tags and unknown content unchanged. |
| 2026-09-03 08:14 | `digdig` `1284/transcript^2101` (`6f0b5ae4-8f99-4a14-b831-3ec9d7d8ee74`) | `fava-old` | Validate only what is strictly necessary; code must tolerate broken events and still work with them. |
| 2026-10-28 11:10 | Claude `db811207-3f40-4f03-ae87-698c2e5b1d16` L889 | `fava-new` | `EventBuilder::from(event)` copies event data while leaving `id`, `sig`, `pubkey`, and `created_at` unset. |
| 2026-11-04 21:40 | `digdig` `49962/transcript^18` (Claude `9417d933` line 19) | `fava-new` | Create `fava-profile` DSL for creating, reading, and editing kind `0` profiles on top of `EventBuilder`, publishable via `fava.publish(profile)`. |
| 2026-11-05 14:26–14:32 | `digdig` `49962/transcript^146`, `^173`, `^262`, `^280` (Claude `9417d933` lines 152, 181, 275) | `fava-new` | Add generic `get`/`set`; use NIP field names (`about`/`picture`); normalize bare NIP-05 domain to `_@domain`; inherit `EventBuilder` methods automatically (`EventBuilderExt`); `fava.publish` takes `EventBuilder`. |
| 2026-11-05 14:36 | `digdig` `49962/transcript^352` (Claude `9417d933` line 370) | `fava-new` | Read and write kind `0` fields as both JSON-stringified `content` and per-field tags (`nostr-protocol/nips#1770`). |
| 2026-11-05 20:22 | `digdig` `49962/transcript^491` (Claude `9417d933` line 516) | `fava-new` | `fava.publish` MUST NOT need to know about `Profile` (or any `EventBuilder`-based wrapper). |
| 2026-11-25 09:09–11:14 | `digdig` `50860/transcript^2138`, `^2375` | `fava-new` | Requested `/profile` REPL command publishing kind `0` edits and approved the plan distinguishing pending lookup from absent profile (`make it so`). |
| 2026-11-25 10:24 | `digdig` `49332/transcript^0` | `fava-new` | Asked how to retrieve a pubkey's kind `0` profile to show its name (`fava.profile(pubkey)` + `name_to_show()`). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors grounded in Pablo's verified requirements are encoded in the executable BDD suite (`crates/fava-profile/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Create, read, and edit a kind 0 `Profile` draft with dual encoding (Priority: P1)

A caller builds a new kind `0` `Profile` using NIP-named setters, generic `get`/`set`, NIP-05 bare-domain normalization, and `EventBuilder` (`EventBuilderExt`) setters, or reads and edits an existing profile event encoded in JSON content, in per-field tags, or both, converting it to an `EventBuilder` for finalization or `fava.publish(profile)`.

**Why this priority**: Constructing, reading, and editing kind `0` events as an `EventBuilder`-backed draft with both JSON content and per-field tags is the core purpose of `fava-profile`.

**Independent Test**: Build a `Profile::new()` with NIP fields, custom keys, bare/full NIP-05 values, and `EventBuilderExt::created_at`; read JSON-only and tag-only kind `0` events; verify finalized kind, JSON content, and per-field tags.

**Acceptance Scenarios** (`crates/fava-profile/tests/features/profile_draft.feature`):

1. **Given** a new empty profile, **When** `name`, `display_name`, `about`, `picture`, `banner`, `website`, `lud16` are set, `nip05` is set to `"f7z.io"`, and creation time is set to `1000` via `EventBuilderExt`, **Then** finalizing for `alice` produces a kind `0` event with creation time `1000`, JSON content containing every field with `"nip05": "_@f7z.io"`, and one tag per field including `["nip05", "_@f7z.io"]`. *(Maps to `FR-001`, `FR-002`, `FR-003`)*
2. **Given** a new empty profile, **When** `nip05` is set to `"pablo@f7z.io"`, generic key `"pronouns"` is set to `"they/them"`, and generic key `"bot"` is set to JSON `true`, **Then** `nip05()` returns `"pablo@f7z.io"`, `get("pronouns")` returns `"they/them"`, and finalizing writes `"bot": true` in JSON content and `["bot", "true"]` in tags alongside `"pronouns"` and `"nip05"`. *(Maps to `FR-002`, `FR-003`)*
3. **Given** an existing kind `0` event by `alice` whose fields exist only in JSON content `{"name":"Alice","about":"Builder"}`, **When** a profile is read from that event, **Then** `name()` is `"Alice"` and `about()` is `"Builder"`. *(Maps to `FR-003`)*
4. **Given** an existing kind `0` event by `bob` with empty content and per-field tags `["name", "Bob"]` and `["picture", "https://example.com/bob.png"]`, **When** a profile is read from that event, **Then** `name()` is `"Bob"` and `picture()` is `"https://example.com/bob.png"`. *(Maps to `FR-003`)*

---

### User Story 2 - Tolerant decoding and unknown-field preservation on edit (Priority: P1)

A caller editing an existing kind `0` profile changes only the fields they touch while preserving unknown JSON keys and unrelated tags, and reading or editing broken or wrong-typed kind `0` events works without failing.

**Why this priority**: Nostr profiles in the wild contain client-specific JSON keys, extra tags, and malformed payloads; Pablo explicitly requires every mutating crate to preserve unknown data and tolerate broken events.

**Independent Test**: Load existing events with unknown JSON keys, unrelated tags, malformed non-JSON content, and wrong-typed JSON values; verify readers return `None` where appropriate while edits preserve unrelated data and recover cleanly.

**Acceptance Scenarios** (`crates/fava-profile/tests/features/profile_draft.feature`):

1. **Given** an existing kind `0` event by `alice` at creation time `1000` with JSON content `{"name":"Alice","custom":{"tier":2},"lud06":"lnurl1old"}` and tag `["t", "nostr"]`, **When** a profile starts from that event, sets `about` to `"my new bio"`, and finalizes for `alice`, **Then** the finalized event has kind `0`, a different id and creation time from the original event, JSON content keeping `name`, `custom`, and `lud06` alongside `about`, and tags keeping `["t", "nostr"]` alongside `["about", "my new bio"]`. *(Maps to `FR-004`)*
2. **Given** an existing kind `0` event by `alice` with raw content `"not valid json"` and tag `["t", "keep"]`, **When** a profile is read from that event, **Then** `name()` and `get("name")` are absent; **When** `name` is set to `"Recovered"` and finalized for `alice`, **Then** the finalized event has JSON content `{"name":"Recovered"}`, keeps `["t", "keep"]`, and adds `["name", "Recovered"]`. *(Maps to `FR-004`)*
3. **Given** an existing kind `0` event by `alice` with raw content `{"name":42,"about":"hello"}`, **When** a profile is read from that event, **Then** `name()` is absent, `get("name")` is JSON `42`, and `about()` is `"hello"`. *(Maps to `FR-004`)*

---

### User Story 3 - Display name fallback via `name_to_show()` (Priority: P1)

A caller rendering a user's name asks `Profile::name_to_show()` for the text to draw: `display_name` when present, falling back to `name`, and `None` when neither has text so the app supplies its own placeholder (such as a shortened `npub`).

**Why this priority**: Keeps name-selection policy in Rust once for all frontends while leaving pubkey shortening and placeholder UI strictly to the app.

**Independent Test**: Call `name_to_show()` on profiles with both `display_name` and `name`, with missing or blank `display_name`, and with neither field set.

**Acceptance Scenarios** (`crates/fava-profile/tests/features/name_to_show.feature`):

1. **Given** a profile with `name` `"pablo"` and `display_name` `"Pablo F"`, **When** `name_to_show` is asked, **Then** it returns `"Pablo F"`. *(Maps to `FR-006`)*
2. **Given** a profile with `name` `"pablo"` and blank `display_name` `"   "`, **When** `name_to_show` is asked, **Then** it returns `"pablo"`. *(Maps to `FR-006`)*
3. **Given** a new empty profile with no `display_name` and no `name`, **When** `name_to_show` is asked, **Then** it returns nothing. *(Maps to `FR-006`)*

---

### User Story 4 - Demand-driven live `fava.profile(pubkey)` and publishing `Profile` via `fava.publish(profile)` (Priority: P1)

An app requests `fava.profile(pubkey)` whenever it renders a pubkey — even with no user logged in — getting `None` immediately (never blocking), triggering a kind `0` subscription through `fava`'s routers, updating reactively on arrival and newer replacements, closing the subscription when dropped, and seeing locally published `fava.publish(profile)` updates immediately for that author only.

**Why this priority**: Demand-driven reactive profile loading and direct `fava.publish(profile)` integration are how every Fava client displays and updates profiles.

**Independent Test**: Wire `Fava` to a scripted mock transport with a fixed-relay router; verify `fava.profile(alice)` sends a kind `0` REQ with no logged-in account, updates on pushed kind `0` events and replacements, sends `CLOSE` on drop, and reflects `fava.publish(profile)` for `alice` without affecting `bob`.

**Acceptance Scenarios** (`crates/fava-profile/tests/features/live_profile.feature`):

1. **Given** a `Fava` instance routed to `"wss://relay.example"` with no logged-in account, **When** the app asks for `alice`'s live profile, **Then** the live profile is initially absent and `Fava` sends a kind `0` subscription request for `alice` to `"wss://relay.example"`; **When** the relay pushes signed kind `0` profiles `"Alice v1"` (at `100`) and `"Alice v2"` (at `200`), **Then** the live profile updates to `"Alice v1"` and then `"Alice v2"`; **When** the live profile handle is dropped, **Then** `Fava` closes that subscription on `"wss://relay.example"`. *(Maps to `FR-005`)*
2. **Given** a `Fava` instance routed to `"wss://relay.example"` with `alice` logged in, **When** `alice` publishes a `Profile` draft with `name` `"Alice"` and `about` `"Nostr builder"` via `fava.publish`, **Then** `fava.profile(alice)` shows `name` `"Alice"` and `about` `"Nostr builder"`, while `fava.profile(bob)` remains absent. *(Maps to `FR-001`, `FR-005`, `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (`Profile` draft built on `EventBuilder` / `EventBuilderExt` and accepted by `fava.publish`)**: `Profile::new()` MUST produce a kind `0` draft implementing `EventBuilderExt` so all `EventBuilder` setters/readers work on `Profile`, and `Profile` MUST convert into `EventBuilder` so `fava.publish(profile)` accepts it without `fava` knowing about `Profile`.
  - Verbatim quotes:
    > "I want to have a fava-profile crate that gives me a nice dsl around reading someone's profile and editing my profile, something like
    > let myProfile = fava_profile::new()
    > .name("Pablo")
    > .image("\<some-url>")
    > .banner("\<some-url>")
    > ...
    > fava.publish(myProfile)
    > it should be based on event builder so it inherits the same properties it does"
    *(2026-11-04 21:40 UTC, `digdig` `49962/transcript^18`, Claude `9417d933` line 19)*
    > "can't it like inherit from EventBuilder so that if a new method is added to it `Profile` automatically gets it?"
    *(2026-11-05 14:32 UTC, `digdig` `49962/transcript^280`)*
    > "I don't want fava.publish to explicitly require knowing about profile or followlist or anything based on event builder; how do we do this properly?"
    *(2026-11-05 20:22 UTC, `digdig` `49962/transcript^491`, Claude `9417d933` line 516)*

- **FR-002 (NIP-named field accessors, generic `get`/`set`, and NIP-05 bare-domain normalization)**: `Profile` MUST expose NIP-named readers/setters (`name`, `display_name`, `about`, `picture`, `banner`, `website`, `nip05`, `lud16`), generic `get`/`set` over arbitrary keys and JSON values, and `set_nip05` normalization of a bare domain (`"f7z.io"` -> `"_@f7z.io"`) while preserving addresses containing `@`.
  - Verbatim quotes:
    > "add a generic get/set"
    *(2026-11-05 14:26 UTC, `digdig` `49962/transcript^146`, Claude `9417d933` line 152)*
    > "1. whatever the nip says, I think it is about/picture, yes
    > 2. yeah"
    *(2026-11-05 14:29 UTC, `digdig` `49962/transcript^173`, Claude `9417d933` line 181 — answering `about`/`picture` vs `bio`/`image` and storing `set_nip05("f7z.io")` as `"_@f7z.io"`)*
    > "nip05 like _@f7z.io are to be rendered and decoded as f7z.io
    > meaning, if I type somewhere a nip05 like "f7z.io" that would translate to _@f7z.io"
    *(2026-05-25 14:55 UTC, `digdig` `8274/transcript^19`, `nmp`)*

- **FR-003 (Dual encoding in JSON-stringified `content` and per-field tags)**: `Profile` MUST write fields to both JSON-stringified `Event::content` and per-field tags (`["name", "Pablo"]`, `["bot", "true"]`), and MUST read fields whether present in JSON content, in tags, or in both (`nostr-protocol/nips#1770`).
  - Verbatim quote:
    > "btw, there was a PR on the nips repo proposing putting the json contents of kind:0s as tags as well in the event since that is more correct.
    > I want the fava-profile to read/write both as json-stringified content as well as tags"
    *(2026-11-05 14:36 UTC, `digdig` `49962/transcript^352`, Claude `9417d933` line 370)*

- **FR-004 (Editing from an existing event with tolerant JSON decoding and preservation of unknown keys & tags)**: `Profile::from(&event)` / `Profile::from(event)` MUST derive a new draft with `id`, `pubkey`, `created_at`, and `sig` unset; partial edits MUST preserve unknown JSON keys and unrelated tags; broken/non-object JSON content and wrong-typed field values MUST NOT fail decoding and MUST still allow reading and editing.
  - Verbatim quotes:
    > "it should be possible to edit my profile like with
    > let myProfile = fava_profile::from(some_existing_event)
    > myProfile.bio("my new bio")
    > fava.publish(myProfile)"
    *(2026-11-04 21:40 UTC, `digdig` `49962/transcript^18`)*
    > "As a rule of thumb, if we don’t know what a tag is, and we need to mutate the event, we leave whatever we don’t understand in place; for this crate, for any crate."
    *(2026-08-24 22:30 UTC, `digdig` `1911/transcript^2696`, `fava-old`)*
    > "content we don't understand MUST remain unchaged when editing."
    *(2026-08-25 15:54 UTC, `digdig` `1911/transcript^4686`, `fava-old`)*
    > "almost all code should allow for completely broken events and still work with them"
    *(2026-09-03 08:14 UTC, `digdig` `1284/transcript^2101`, `fava-old`)*
    > "$event2 = EventBuilder::from($event1).add_tag(["new-tag"]).finalize(\<mypubkey>) --- ::from() here would get the event1's data, null id, sig, pubkey, and created_at, the rest stays the same"
    *(2026-10-28 11:10 UTC, Claude `db811207` L889)*

- **FR-005 (Demand-driven live kind `0` loading via `fava.profile(pubkey)`)**: `FavaProfile::profile(&self, key)` MUST return a lazy `LatestQuery<Profile>` whose `.start().live()` returns a `Live<Option<Profile>>` immediately (without blocking or spinners, working with no logged-in account), subscribes to `{kinds: [0], authors: [key]}` under `fava`'s installed routers, updates reactively as kind `0` events and newer replacements arrive (or are published locally), isolates profiles per author, and closes the subscription when dropped.
  - Verbatim quotes:
    > "the tokenizer shouldn't trigger the retrieval, instead the presentation later (swift, android, tui, etc) should say "hey, I want to render the name of the user, give me the name) which should trigger the whole flow the I outlined -- does that make sense?"
    *(2026-05-25 10:32 UTC, `digdig` `9306/transcript^2`, `nmp`)*
    > "there should NEVER be any spinner -- things should be rendered on a best-effort possible, if we don't have the data (yet?) we show something else, for example for a display name we might show the pubkey until the kind:0 arrives -- the app shouldn't show "loading" it should just react to showing the right thing when the kind:0 becomes available"
    *(2026-05-25 17:08 UTC, `digdig` `8274/transcript^30`, `nmp`)*
    > "even though there's no user logged in, it would retrieve the kind:0 and kind:10002 of that pubkey anyway -- an application MUST work retrieving real data even if there's no signed in user!"
    *(2026-05-25 18:38 UTC, `digdig` `8274/transcript^31`, `nmp`)*
    > "NO event should trigger a kernel requesting the kind:0 of the author... EVER! That is ALWAYS the concern of the presentation layer to say "I need to render a kind:0 of a user""
    *(2026-05-30 08:19 UTC, `digdig` `8752/transcript^18`, `nmp`)*

- **FR-006 (`name_to_show()` fallback without backend pubkey formatting)**: `Profile::name_to_show()` MUST return `display_name` if present and non-blank, else `name` if present and non-blank, and `None` when neither has text — never fabricating a shortened `npub` or placeholder string.
  - Verbatim quotes:
    > "pperShortNpub authorDisplay... this is all presentation level-concerns! the backend should provide a fucking complete pubkey!!!"
    *(2026-05-25 10:54 UTC, `digdig` `9306/transcript^5`, `nmp`)*
    > "NMP shouldn't decide how things are rendered, it should provide the event id or pubkey or whatever and apps determine how they are rendered -- if an app decides to use shortNpub or Last4CharsOfNpub or whatever, that's the apps' call to make."
    *(2026-05-25 10:54+ UTC, `digdig` `9306/transcript^11`, `nmp`)*
    > "1. the placeholder should be the user's shortened npub -- not a "Resolved Profile" bullshit"
    *(2026-05-28 08:12 UTC, `digdig` `10984/transcript^1`, `nmp`)*

- **FR-007 (Publishing a `Profile` draft via `fava.publish(profile)`)**: Passing a `Profile` directly to `fava.publish(profile).start()?` MUST finalize and sign it as the active account without `fava` importing or special-casing `fava-profile`, making the published profile immediately visible to `fava.profile(author)`.
  - Verbatim quote:
    > "fava.publish() is supposed to take an event builder and finalize it... and this should be based on an event builder..."
    *(2026-11-05 14:31 UTC, `digdig` `49962/transcript^262`, Claude `9417d933` line 275)*

### Key Entities

- **`Profile`**: Kind `0` event draft wrapping `EventBuilder`. Implements `EventBuilderExt`, `Default`, `From<&Event>`, `From<Event>`, and `Into<EventBuilder>`.
- **`FavaProfile`**: Extension trait implemented for `Fava`, exposing `fava.profile(key) -> LatestQuery<Profile>`.
- **`profile_for_edit` & `ProfileReadError`**: Finite profile lookup helper returning `Result<Profile, ProfileReadError>` for editing flows (`/profile`) that must distinguish unresolved routing or relay failure from an absent profile.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-profile` or encoded in its BDD suite:

- **`bio`/`image` setter/reader aliases**: Ruled out 2026-11-05 (`49962/transcript^173`): use the NIP keys `about`/`picture` only; no aliases.
- **Separate `fava_profile::wrap` reader type**: Dropped in favour of one `Profile` type (`Profile::from(&event)`) matching `FollowList` and `List`.
- **`lud06`, field removal/deletion API, multi-value tag API, and presence-only tags (e.g. `["bot"]`)**: Explicitly omitted as unrequested (`docs/specs/profile.md` A9).
- **Automatic merging or rebasing concurrent kind `0` edits**: Deferred 2026-09-04 (`1153/transcript^5617`); `fava-publications` owns publication, and `Profile` builds the next complete event.
- **Pubkey shortening, placeholder strings (`"Resolved Profile"`), or loading spinners**: Strictly presentation/app concerns (`9306/transcript^5`, `^11`; `8274/transcript^30`; `10984/transcript^1`).
- **Event-triggered or kernel-driven background kind `0` prefetching**: Explicitly prohibited (`8752/transcript^18`).
- **Relay selection, outbox/indexer routing logic, signing, or `Profile::finalize`**: Owned by `fava-routing`, `fava-router-outbox`, `fava-signer`, `fava-event-builder`, and `fava`.

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-profile/src/lib.rs` (covered by unit tests in `src/lib.rs` and `src/live_tests.rs`) or in crate documentation, **not** in BDD, because they were extrapolated by agents or contain drift that Pablo has not ruled on:

1. **Tag-over-content conflict precedence and exit-time sync rules (`docs/specs/profile.md` A12, A13, A14)**:
   - *Current code*: When a field exists in both tags and JSON content with different values, the first tag wins on read; `From<&Event>` performs no sync, and `From<Profile> for EventBuilder` syncs content keys and the 8 `NAMED_KEYS` tag-only fields into both encodings while leaving already-agreeing keys (and extra duplicate tags) untouched.
   - *Provenance*: On 2026-11-05 (`9417d933` lines 408–430), agents noted `nips#1770` does not specify conflict precedence and resolved it internally in favour of tags without a user reply.
   - *Open question for Pablo*: Confirm whether tag-wins conflict resolution and exit-time sync of the 8 `NAMED_KEYS` should be promoted into user-level BDD.
2. **Stale documentation claims in `fava-profile` (`crates/fava-profile/src/lib.rs` L24, `crates/fava-profile/README.md` L92, `docs/specs/profile.md` L110 & L144–146)**:
   - *Observed drift*: `lib.rs`, `README.md`, and `docs/specs/profile.md` still claim that with `fava-router-outbox` installed, `fava.profile(key)` queries indexers for kind `0` — contradicting Pablo's 2026-11-06 ruling (`docs/EXPLICIT_REQUIREMENTS.md` L5271, also flagged in `specs/006-outbox-router-correctness/spec.md`) deferring indexer reads of kinds `0`/`3`/`1xxxx`. Additionally, `docs/specs/profile.md` L144–146 still claims `fava-profile` depends only on `fava-event-builder`, `fava-primitives`, and `serde_json`, predating `fava`, `fava-live`, and `fava-relay`.
3. **`nip05()` raw `"_@domain"` return vs display formatting (`docs/specs/profile.md` A6 vs `8274/transcript^19`)**:
   - *Current code*: `set_nip05("f7z.io")` writes `"_@f7z.io"`, and `nip05()` returns `"_@f7z.io"` as stored.
   - *Provenance*: On 2026-05-25 (`8274/transcript^19`), Pablo said *"when rendering a _@f7z.io it should also render nicely"*; on 2026-11-05 (`9417d933` line 147/181), the agent proposed keeping display stripping in the presentation layer and Pablo replied *"yeah"* to storing `_@f7z.io`.
   - *Open question for Pablo*: Should `fava-profile` keep returning raw `"_@f7z.io"` from `nip05()`, or also provide a display helper analogous to `name_to_show()`?
4. **`profile_for_edit` free-function shape and `ProfileReadError` variants (`crates/fava-profile/src/lib.rs` L49–127, `docs/specs/profile.md` A20)**:
   - *Current code*: Exposed as a free async function `fava_profile::profile_for_edit(&fava, key) -> Result<Profile, ProfileReadError>` with `{NoRelays, Relay { url, message }, Closed}`.
   - *Provenance*: Pablo approved the `/profile` REPL plan (`50860/transcript^2367`, `^2375`) that required distinguishing pending lookup from an absent profile, while the free-function shape (unlike `FavaProfile::profile` hanging off `fava`) and error enum variants were agent-designed.
5. **`set(key, Value::Null)` encoding (`docs/specs/profile.md` A5)**:
   - *Current code*: Writes `"key": null` in JSON content and drops tags named `key` rather than deleting the JSON key. Agent-chosen detail.
6. **`Profile::from(&non_kind_0_event)` forcing kind to `0` (`docs/specs/profile.md` A7)**:
   - *Current code*: Forces kind to `0` regardless of source event kind. Agent-chosen to match `FollowList::from`.
7. **`name_to_show()` whitespace-only trimming & non-string skipping (`docs/specs/profile.md` A19)**:
   - *Current code*: Trims whitespace when deciding whether `display_name` or `name` is blank and skips non-string JSON values. Consistent with `name_to_show()` fallback intent, though the exact trimming rule was agent-refined in `docs/specs/swift-bindings.md` A22.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-profile/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented edge cases, unapproved conflict policies, or out-of-crate responsibilities.
- **SC-003**: `fava-profile` names zero hardcoded relay URLs and keeps signing, publishing, and pubkey shortening outside the crate.
- **SC-004**: `cargo test -p fava-profile --test bdd`, `rustfmt --edition 2024 --check crates/fava-profile/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-profile --test bdd -- -D warnings` pass cleanly.
