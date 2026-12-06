# Feature Specification: `fava-simple-groups`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-simple-groups`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/protocols.md`, `docs/specs/boundaries.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, unapproved validations, or out-of-crate concerns are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-simple-groups` provides NIP-29 simple-group publishing, management drafts (kinds `9000`–`9022`), group state decoding and reads (kinds `39000`–`39002`), kind-`10009` saved simple-group lists (built on `fava-nip51`), relay discovery, and reactive attributed group composition on top of `fava`.

- **Owns**:
  - `SimpleGroup`: handle holding a non-empty group id (retained as supplied) and a non-empty fixed array of relay URLs (parsing delegated to `fava-primitives::RelayUrl::parse`).
  - Kind-blind group publishing (`SimpleGroupPublish::publish(&fava, draft)`): accepts drafts only (`impl EventBuilderExt + Into<EventBuilder>`, rejecting finalized `Event` and `&Event` at compile time), appends absent `h` tag(s) for one group or a collection of groups, and delegates to `fava.publish(draft).only_on_relays(...)` without altering `fava` or introducing a group publisher wrapper.
  - NIP-29 management drafts (kinds `9000`, `9001`, `9002`, `9005`, `9007`, `9008`, `9009`, `9010`, `9021`, `9022`), returning ordinary `EventBuilder` (or `SimpleGroupMetadataEdit` implementing `EventBuilderExt`), without pinning an author or over-validating inputs.
  - NIP-29 group state decoding and reads: per-relay lazy `LatestQuery` reads in the handle's supplied relay order for kind-`39000` metadata (`group.metadata(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)>`), kind-`39001` administrators (`group.admins(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)>`), and kind-`39002` members (`group.members(&fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)>`), with pure decoders (`SimpleGroupMetadata::from_event`, `SimpleGroupAdmins::from_event`, `SimpleGroupMembers::from_event`) preserving `event_id` and `relay_pubkey` and tracking one newest state event per `(relay, group)` per state kind by `(created_at, id)`, plus `simple_groups_on`, `group.content_subscribe(&fava, configure)`, and `simple_group_filter`.
  - Kind-`10009` saved simple-groups list (`fava_simple_groups::List` built on `fava-nip51::List`) for public and encrypted `group` and `r` rows, plus `saved_simple_groups`, `simple_group_list`, and `simple_groups_saved_by` preserving saver attribution.
  - Reactive attributed group composition (`simple_groups_saved_by`, `simple_groups_admined_by`, `simple_groups_membered_by`, and `SimpleGroupQueries::{with_metadata, content_subscriptions}`) supporting OR (`union`) over live people queries such as follows of the current account.
- **Does NOT own**:
  - Content event kinds (no kind `9` chat, kind `11` thread, kind `1`, kind `1111`, or kind `30023` ownership or special-casing).
  - Wrapper types for relay arrays (`RelayScope`, `WriteRelays`), group collections (`Groups`), group ids (`SimpleGroupId`), or a `SimpleGroupError` wrapping query errors.
  - Relay URL normalization, event signature/id verification, generic tag-count/size bounds, query limits/caps, signing/author selection, live-changing relay lists, or NIP-29 `previous` tags.
  - Encryption/decryption or generic list mechanics (`fava`, `fava-signer`, `fava-event-builder`, and `fava-nip51` own those).
  - Any awareness inside `fava` core (`fava` does not know `fava-simple-groups` exists).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-28 07:51–08:14 | `digdig` `10991/transcript^0`, `^3`, `^4` (`d9be7578-af06-4047-a00f-92ab4fa1189d`) | `nmp` | Single kind-blind publish function for any event; NIP-29 understands only NIP-29 kinds (`390xx`, `90xx`, etc.), never other crates' replies or kinds. |
| 2026-06-30 08:16 | `digdig` `15847/transcript^209` (`019f1771-3da5-7d63-9dec-133bf4f1759a`) | `nmp` | NIP-29 does not own kind `9` or kind `11`. |
| 2026-07-28 15:37–22:43 | `digdig` `11308/transcript^20`, `^21`, `^45`, `^48`, `^62` (`e818c1a1-a463-4012-8173-16fb56289f5a`) | `nmp` | No "foreign" kinds; `group.publish(...)` adds `h` tag and routes to group relay; `remove_user`/`join_request`/9xxx ops are in scope and need BDD scenarios. |
| 2026-07-29 11:00–11:55 | `digdig` `11308/transcript^92`, `^93`, `^98`, `^102` (`e818c1a1-a463-4012-8173-16fb56289f5a`) | `nmp` | A single group can span multiple relays; surface per-relay versions of state events; use ordinary live queries and kill `group_discovery_demand`. |
| 2026-08-12 08:45–16:00 | `digdig` `17599/transcript^8` (`019ff524`), `17541/transcript^10616`, `^10792`, `^11001`, `^12722` (`019ff067`) | `nmp` | Kind `10009` belongs to the NIP-29 crate; relay lists are plain arrays (not a wrapper); keep saver attribution on kind-`10009` reads; NIP-29 does not repeat ingestion checks. |
| 2026-08-17 18:50–20:02 | `digdig` `9449/transcript^10`, `^19` (`8cd692be-4e6d-425e-98e9-cd119b476aea`) | `nmp` | No `RelayScope` wrapper (just a simple array); `groups.publish(...)` adds `h` tag and publishes to the group's relays. |
| 2026-08-24 08:08–20:07 | `digdig` `1630/transcript^15` (`cce992c3`), `1911/transcript^1517`–`^1587`, `^1998` (`01a03010`) | `fava-old` | Exclusively use `SimpleGroup*` vocabulary (no bare `Group`); no signature/id/tag-count/query checks or `SimpleGroupError::Query`; group requires at least one relay at construction; kind `10009` stays in simple groups. |
| 2026-08-25 16:53–18:38 | `digdig` `1911/transcript^4916`, `^5060` (`01a03010`) | `fava-old` | Collapsing duplicate relays is YAGNI; kind-blind prepare for any event kind; refuse empty group id at construction (`A2`). |
| 2026-08-26 11:51–12:39 | `digdig` `1911/transcript^6933`, `^6936` (`01a03010`), `1860/transcript^89` (`01a03df0`) | `fava-old` | No 4096 query cap in simple groups; one event can belong to multiple groups; no mandatory query limit. |
| 2026-08-28 04:23–13:01 | `digdig` `1937/transcript^476`, `^731`, `^751` (`01a044cb`) | `fava-old` | Simple-group builders return `EventBuilder`; minimum validation (do not reject empty inputs); no content kind is special or optional-defaulted. |
| 2026-09-03 22:04 | `digdig` `1153/transcript^806` (`01a066cf`) | `fava-new` | Composable DSL turning into queries (`bookmarked_groups_by(followed_by(current_pubkey))`) and typed metadata mapping (`metadata.name`). |
| 2026-09-07 10:22 | `docs/specs/protocols.md` L773 (`01a07702`) | `fava-new` | Skip NIP-29 `previous` tags for now. |
| 2026-09-17 15:01–15:06 | `digdig` `1193/transcript^336`, `^360` (`01a0af10`) | `fava-new` | Remove live-changing relay lists; simple groups use fixed relays only. |
| 2026-09-30 14:14–14:33 | `digdig` `1117/transcript^368`, `^489`, `^650` (`01a0f256`) | `fava-new` | Drop `SimpleGroupId`; `SimpleGroup::new("id", ["relay1"])` always takes a string id and relay-string array, delegating URL parsing/normalization to its existing owner. |
| 2026-11-02 11:56 | `digdig` `48997/transcript^572` (`7d04c8c2`) | `fava-new` | `fava_simple_groups::List` built on `fava-nip51` for kind `10009` (`add_group`, `add_relay`, public and encrypted rows). |
| 2026-11-09 | `digdig` `49113/transcript^517` (`2d8c4ab5`) | `fava-new` | **Supersedes EventBuilder `.simple_group(...)` extension**: `group.publish(&fava, event_builder).start()` adds `h` if absent and publishes to group relays; trust what group relays return (no NIP-11 `self` gate). |
| 2026-11-09 | `digdig` `50739/transcript^428`, `^805`, `^825`, `^1263`, `^1331`, `^1358`, `^1668`, `^1926`, `^3808` (`01a1bf4c`) | `fava-new` | Defer per-relay metadata versions for now (latest `created_at` wins via ordinary `fava-events` filter); replace `events_in` with `group.content_subscribe` where caller owns limit; reactive composition for list `{bookmarked, admined}` (OR) and feed `{bookmarked, admined, membered}` (OR) of follows of current pubkey. |
| 2026-12-06 | `docs/specs/protocols.md` (current conversation) | `fava2` | Tighten `SimpleGroupPublish::publish` to drafts only (`impl EventBuilderExt + Into<EventBuilder>`) so finalized `Event`/`&Event` cannot be re-authored by mistake; publish already-signed events via `fava.publish(signed_event).only_on_relays(...)`. |
| 2026-12-06 | `docs/EXPLICIT_REQUIREMENTS.md` & `docs/specs/protocols.md` (current conversation) | `fava2` | Make all three NIP-29 state reads (`metadata`, `admins`, `members`) per-relay `LatestQuery` snapshots (no group-wide `metadata` read), keep `event_id` and `relay_pubkey` on all three snapshots, track one newest state event per `(relay, group)` per state kind (rejecting multi-signer unioning on one relay as YAGNI), and include Swift/UniFFI bindings for all three reads and reactive subscription lifecycle/progress visibility. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-simple-groups/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Manage a simple group with NIP-29 action drafts (Priority: P1)

A caller prepares NIP-29 management drafts (kinds `9000`–`9022`) on a `SimpleGroup` handle—assigning or removing users, editing metadata while preserving unknown rows and child order, deleting events, creating or deleting groups, creating invites, replacing or clearing pins, and requesting to join or leave—receiving ordinary editable drafts tagged with the group's `h` id and no pinned author.

**Why this priority**: Pablo explicitly ruled that 9xxx group management operations are in scope and must be covered by executable BDD scenarios (`11308/transcript^48`, `^62`).

**Independent Test**: Construct a `SimpleGroup` and prepare each management action draft, finalizing it with an arbitrary author key and verifying the exact event kind and tag rows.

**Acceptance Scenarios** (`crates/fava-simple-groups/tests/features/management.feature`):

1. **Given** a simple group `pizza`, **When** I prepare its `put-user` draft, **Then** its event kind is `9000` and its rows are `["h", "pizza"]` and `["p", "{bob}", "moderator", "gardener"]`. *(Maps to `FR-004`)*
2. **Given** a simple group `pizza`, **When** I prepare its `remove-user` draft, **Then** its event kind is `9001` and its rows are `["h", "pizza"]` and `["p", "{bob}"]`. *(Maps to `FR-004`)*
3. **Given** a simple group `pizza`, **When** I prepare its `edit-metadata` draft, **Then** its event kind is `9002` and its rows are `["h", "pizza"]` and `["name", "Pizza Lovers"]`. *(Maps to `FR-004`)*
4. **Given** a simple group `pizza` whose current metadata has an unknown row `["x", "keep"]` and ordered children `second`, `first`, **When** editing metadata with a new name, **Then** its event kind is `9002` and its rows preserve `["child", "second"]`, `["x", "keep"]`, and `["child", "first"]` under `["h", "pizza"]`. *(Maps to `FR-004`, `FR-005`)*
5. **Given** a simple group `pizza`, **When** I prepare its `delete-event` draft, **Then** its event kind is `9005` and its rows are `["h", "pizza"]` and `["e", "{event}"]`. *(Maps to `FR-004`)*
6. **Given** a simple group `pizza`, **When** I prepare its `create-group` draft, **Then** its event kind is `9007` and its row is `["h", "pizza"]`. *(Maps to `FR-004`)*
7. **Given** a simple group `pizza`, **When** I prepare its `delete-group` draft, **Then** its event kind is `9008` and its row is `["h", "pizza"]`. *(Maps to `FR-004`)*
8. **Given** a simple group `pizza`, **When** I prepare its `create-invite` draft, **Then** its event kind is `9009` and its rows are `["h", "pizza"]` and `["code", "welcome"]`. *(Maps to `FR-004`)*
9. **Given** a simple group `pizza`, **When** I prepare its `update-pin-list` draft with an event id and an addressable coordinate, **Then** its event kind is `9010` and its rows are `["h", "pizza"]`, `["e", "{event}"]`, and `["a", "{address}"]`. *(Maps to `FR-004`)*
10. **Given** a simple group `pizza`, **When** I prepare its `clear-pins` draft, **Then** its event kind is `9010` and its row is `["h", "pizza"]`. *(Maps to `FR-004`)*
11. **Given** a simple group `pizza`, **When** I prepare its `join` draft without a code, **Then** its event kind is `9021` and its row is `["h", "pizza"]`. *(Maps to `FR-004`)*
12. **Given** a simple group `pizza`, **When** I prepare its `join-with-code` draft, **Then** its event kind is `9021` and its rows are `["h", "pizza"]` and `["code", "welcome"]`. *(Maps to `FR-004`)*
13. **Given** a simple group `pizza`, **When** I prepare its `leave` draft, **Then** its event kind is `9022` and its row is `["h", "pizza"]`. *(Maps to `FR-004`)*

---

### User Story 2 - Construct simple groups and publish any event kind pinned to group relays (Priority: P1)

A caller constructs a `SimpleGroup` from a non-empty string id and a non-empty array of relay URL strings, then publishes any caller-chosen event kind to one group or multiple groups through `publish(&fava, draft).start()`. Publishing appends absent `h` tag(s) without duplicating existing ones, targets only the selected groups' relays, and uses `fava`'s ordinary signing/session settings.

**Why this priority**: Kind-blind publishing with automatic `h`-tag attachment and relay pinning is the foundational NIP-29 workflow Pablo repeatedly insisted on across NMP, Fava v1, and fava2.

**Independent Test**: Construct valid and invalid `SimpleGroup` handles and publish arbitrary-kind drafts against `MockTransport`, asserting finalized tags, target relays, zero traffic to outside relays, and explicit session override.

**Acceptance Scenarios** (`crates/fava-simple-groups/tests/features/publishing.feature`):

1. **Given** an empty group id or an empty relay list or a non-websocket relay URL, **When** constructing a `SimpleGroup`, **Then** construction fails; **When** constructing with `"pizza"` and `["wss://two.example", "wss://one.example", "wss://two.example"]`, **Then** construction succeeds and preserves the id and supplied relay order. *(Maps to `FR-001`)*
2. **Given** a logged-in account and a simple group `pizza` on `wss://pizza.example`, **When** publishing a kind-`9999` draft with content `"hello group"` via `group.publish(&fava, draft).start()`, **Then** the published event keeps kind `9999` and content `"hello group"`, carries `["h", "pizza"]`, and targets only `wss://pizza.example`. *(Maps to `FR-002`)*
3. **Given** a logged-in account and simple groups `pizza` on `wss://pizza.example` and `pasta` on `wss://pasta.example`, **When** publishing a kind-`1` draft that already carries `["h", "pizza"]` into `[&pizza, &pasta]` with an extra outside relay requested, **Then** the published event keeps `["h", "pizza"]` once, appends `["h", "pasta"]`, targets only `wss://pizza.example` and `wss://pasta.example`, and never connects to the outside relay. *(Maps to `FR-002`, `FR-003`)*
4. **Given** a logged-in default account and an explicit session for `bob`, **When** publishing a `pizza` join request with `.with_session(bob)`, **Then** the event sent on the wire to `wss://pizza.example` is signed by `bob` and accepted on `wss://pizza.example`. *(Maps to `FR-002`, `FR-004`)*

---

### User Story 3 - Decode and read per-relay group metadata, admins, members, and content from selected relays (Priority: P1)

A caller decodes kind-`39000` metadata, kind-`39001` administrator, and kind-`39002` member events (preserving `event_id` and `relay_pubkey`), reads per-relay `LatestQuery` state snapshots for `metadata`, `admins`, and `members` in supplied relay order (tracking the single newest event per `(relay, group)` per state kind without NIP-11 waits, distinguishing present empty state from confirmed absent state, and surfacing native subscription lifecycle/progress separately from retained last-known snapshots), and subscribes to caller-chosen group content kinds restricted to the group's relays.

**Why this priority**: Reading typed per-relay group state snapshots with authorizing event identity and honest relay availability alongside arbitrary content kinds through ordinary `fava` queries is the read half of NIP-29.

**Independent Test**: Feed signed kind-`39000`/`39001`/`39002` events into `MockTransport` relays and verify `SimpleGroupMetadata::from_event`, `SimpleGroupAdmins::from_event`, `SimpleGroupMembers::from_event`, per-relay `group.metadata(&fava)`, `group.admins(&fava)`, `group.members(&fava)` (both one-shot and ongoing live with `CLOSED`/disconnect/reconnect), and `group.content_subscribe(&fava, ...)`.

**Acceptance Scenarios** (`crates/fava-simple-groups/tests/features/state_and_content.feature`):

1. **Given** a kind-`39000` event for `pizza` with name, about, flags (`private`, `closed`), `supported_kinds` including an unreadable token, ordered `child` rows, and an unknown row, **When** decoded via `SimpleGroupMetadata::from_event`, **Then** typed fields plus `event_id` and `relay_pubkey` decode while skipping malformed optional entries and all original rows remain in `tags`. *(Maps to `FR-005`)*
2. **Given** a simple group `pizza` spanning `wss://one.example` and `wss://two.example` serving distinct kind-`39000` metadata events (including a newer replacement signed by a different key on one relay), **When** observing per-relay `group.metadata(&fava)`, **Then** each relay's `LatestQuery<SimpleGroupMetadata>` stays isolated to its own relay in supplied order, retains `event_id` and `relay_pubkey`, ignores older arrivals, and switches completely to the single newest event on that relay. *(Maps to `FR-006`)*
3. **Given** a simple group `pizza` spanning `wss://one.example` and `wss://two.example` where each relay publishes its own kind-`39001` admins and kind-`39002` members events (including malformed `p` tags, empty admin roles, zero-`p`-tag present empty events, and a newer event from another signer), **When** reading per-relay `group.admins(&fava)` and `group.members(&fava)`, **Then** each relay's `LatestQuery<SimpleGroupAdmins>` / `LatestQuery<SimpleGroupMembers>` returns `Some(snapshot)` carrying `event_id`, `relay_pubkey`, and ordered decoded entries (never unioning across signers, skipping malformed `p` tags, stripping empty roles, and distinguishing present empty `Some` from absent `None`) without waiting on NIP-11. *(Maps to `FR-007`)*
4. **Given** an ongoing live per-relay state read that has reached EOSE with a snapshot, **When** the relay sends `CLOSED` or disconnects and reconnects, **Then** native request progress and relay connection status surface the refusal or reconnect catch-up (`eose == false`) separately from the retained last-known snapshot. *(Maps to `FR-006`, `FR-007`)*
5. **Given** a simple group `pizza` on `wss://one.example`, **When** subscribing via `group.content_subscribe(&fava, |f| f.kinds([1, 42]).limit(25))`, **Then** the `REQ` sent to `wss://one.example` carries `#h: ["pizza"]`, `kinds: [1, 42]`, and `limit: 25`, and no other relay is queried. *(Maps to `FR-008`)*

---

### User Story 4 - Read and edit kind-10009 saved simple-group lists via `fava-nip51` (Priority: P1)

A caller constructs and edits kind-`10009` saved simple-group lists (`fava_simple_groups::List`) containing public and encrypted `group` and `r` (relay) rows, preserving unknown rows and existing ciphertext on public-only edits, gating private edits on encryption, and reading saved groups with saver attribution via `saved_simple_groups`.

**Why this priority**: Pablo explicitly placed kind `10009` inside `fava-simple-groups` (2026-08-12, 2026-08-24) and asked for `fava_simple_groups::List` on top of `fava-nip51` with `add_group` and `add_relay` (2026-11-02).

**Independent Test**: Build, edit, encrypt, finalize, and decrypt kind-`10009` drafts using `fava_simple_groups::List` and `saved_simple_groups`, verifying tags, content preservation, encryption gating, and saver attribution.

**Acceptance Scenarios** (`crates/fava-simple-groups/tests/features/saved_lists.feature`):

1. **Given** an empty kind-`10009` list, **When** adding a two-relay group `pizza` and a browser relay `wss://browser.example` and finalizing for `alice`, **Then** the finalized event has kind `10009`, two `group` rows (one per relay) and one `r` row, and `saved_simple_groups` returns two `(alice, SimpleGroup)` entries each keeping its single relay while skipping malformed rows. *(Maps to `FR-009`)*
2. **Given** an existing undecrypted kind-`10009` event with opaque ciphertext `"ciphertext-nip04?iv=abc"`, a named group row `["group", "pizza", "wss://pizza.example", "Pizza Lovers"]`, and an unknown tag `["x", "keep"]`, **When** removing `pizza` and adding relay `wss://browser.example` without encrypting, **Then** finalizing succeeds, preserves `"ciphertext-nip04?iv=abc"` byte for byte, removes the named `pizza` row, keeps `["x", "keep"]`, and adds `["r", "wss://browser.example"]`. *(Maps to `FR-009`, `FR-010`)*
3. **Given** a logged-in account and a decrypted kind-`10009` event carrying an unknown encrypted row `["x", "secret-extra"]` and an encrypted group `old`, **When** adding a private group `pizza` and a private relay `wss://private.example`, **Then** finalizing before encrypting fails as unencrypted; **When** encrypting via `fava` and finalizing, **Then** decrypting via `fava` preserves `["x", "secret-extra"]` and exposes both `old` and `pizza` plus `wss://private.example`. *(Maps to `FR-010`)*

---

### User Story 5 - Compose reactive attributed group lists and content feeds with OR over live follows (Priority: P2)

A caller composes `simple_groups_saved_by`, `simple_groups_admined_by`, and `simple_groups_membered_by` over `fava.follows(fava.current_pubkey())` with `union` (OR semantics) to produce a live metadata-enriched group list (`bookmarked OR admined`) and a live content feed (`bookmarked OR admined OR membered`) that retain attribution, keep groups with unavailable metadata as `None`, isolate relays per handle, and update live when follows change.

**Why this priority**: Pablo explicitly asked for this exact reactive composition (`50739/transcript^1668`, `^1926`) and asked whether `fava-simple-groups` has BDD scenarios (`^3808`).

**Independent Test**: Wire `fava.follows(fava.current_pubkey())` into `simple_groups_saved_by`, `simple_groups_admined_by`, and `simple_groups_membered_by`, enrich the list with `.with_metadata(&fava)`, build a `Feed` from `.content_subscriptions(&fava, ...)`, and mutate the follow list live on `MockTransport`.

**Acceptance Scenarios** (`crates/fava-simple-groups/tests/features/composition.feature`):

1. **Given** `owner` follows `alice` (who bookmarks `saved-only` on `red` and administers `admin-only` on `blue`) and `bob` (who is a member of `member-only` on `blue`), with metadata present only for `saved-only`, **When** composing `bookmarked.union(admined).with_metadata(&fava)` and `Feed::new(bookmarked.union(admined).union(membered).content_subscriptions(...))`, **Then** the enriched list includes `(alice, saved-only, Some("Saved room"))` and `(alice, admin-only, None)` (OR, retaining unknown metadata), and the feed delivers content from `saved-only`, `admin-only`, and `member-only` while excluding a same-id post from a different relay; **When** `owner` unfollows `alice`, **Then** the feed and list reactively drop `alice`'s groups and retain `bob`'s `member-only` content. *(Maps to `FR-011`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (`SimpleGroup` construction from string id and non-empty relay-string array)**: `SimpleGroup::new(id, relays)` MUST accept a string id and a collection of relay URL strings, refuse an empty id or empty relay collection, delegate relay URL parsing/normalization to `RelayUrl::parse` (never implementing URL normalization inside `fava-simple-groups`), and retain the supplied id and relay order without collapsing duplicates.
  - Verbatim quotes:
    > "in the mean time; $openspec-propose via a subagent to modify the simple groups new thing to take just a fucking string and a relay string
    > the normalization better not be coded in the simple groups; simple groups should obviously know nothing about how to turn the url it received to the relay url -- that belongs wherever is curreltny being done"
    *(2026-09-30 14:14 UTC, `digdig` `1117/transcript^489`)*
    > "so the api would then be simplegroup:new(\"id\", [\"relay1\"]), right? always an array, right?"
    *(2026-09-30 14:33 UTC, `digdig` `1117/transcript^650`)*
    > "yeah, one thing though; I want to be able to provide multiple relays as part of a single group, since a group can, sharing the same h group id, be present in two relays."
    *(2026-07-29 11:00 UTC, `digdig` `11308/transcript^92`)*
    > "2. its kinda yagni tbh" *(on deduplicating relays)* / "A2. B1, C2" *(refusing empty group id)*
    *(2026-08-25 16:53 & 18:38 UTC, `digdig` `1911/transcript^4916`, `^5060`)*

- **FR-002 (Kind-blind group publishing with automatic `h` tag, drafts-only input, and relay pinning)**: `group.publish(&fava, draft)` MUST accept drafts only (`impl EventBuilderExt + Into<EventBuilder>`, rejecting finalized `Event` and `&Event` at compile time), accept any event kind (no "foreign" kinds, no special content kind), append `["h", group.id()]` if absent while preserving existing rows and fields, pin publishing to the group's relays (`only_on_relays`), and return `fava`'s ordinary `PublishBuilder` so signing and session overrides work through `fava`.
  - Verbatim quotes:
    > "nmp.nip29 MUST have a SINGLE function to publish ANY event! it doesn't know ANYTHING about how other kinds' replies are published, it doesn't know ANYTHING about concerns of other crates -- all nip29 crate understands is concerns of nip29 -- group creation, group mgmt, group discovery, and all group* things"
    *(2026-06-28 08:14 UTC, `digdig` `10991/transcript^4`)*
    > "'foreign kinds'???? there are no \"foreign\" kinds"
    *(2026-07-28 15:39 UTC, `digdig` `11308/transcript^21`)*
    > "Q1. group.publish(&fava, event_builder).start() -> instead of an .simple_group(...) in the event builder. It sets the h tag (if it wasnt set), and calls with the appropriate relays function so it publishes to the correct relays
    > no need to change fava.* with simple groups functions"
    *(2026-11-09, `digdig` `49113/transcript^517`)*
    > "I kinda like option 2 as a way to not accidentally publish someone else's event with the user keys -- but not sure if there's a lot of machinery involved in supporting that. I don't care about group.publish() supporting publishing someone else's event. doing fava.publish(signed_event).only_on_relays.... would be totally fine"
    *(2026-12-06, `docs/specs/protocols.md`)*

- **FR-003 (Multi-group event publishing)**: Publishing one event to several simple groups MUST append each absent group's `h` tag and deliver the single signed event to the union of their selected relays.
  - Verbatim quotes:
    > "how would I publish a kind:9999 in 2 different groups in the same event?"
    > "that's a broken design then -- an event should be able to exist in multiple groups -- how could the dsl/api/architecture support that?"
    *(2026-08-26 12:06 UTC, `digdig` `1860/transcript^74`, `^89`)*

- **FR-004 (NIP-29 management drafts, kinds `9000`–`9022`)**: `SimpleGroup` MUST provide management draft builders for `put_user` (`9000`), `remove_user` (`9001`), `edit_metadata` (`9002`), `delete_event` (`9005`), `create_group` (`9007`), `delete_group` (`9008`), `create_invite` (`9009`), `update_pin_list` (`9010`), `join_request` (`9021`), and `leave_request` (`9022`), each carrying `["h", group.id()]`, pinning no author, returning an editable `EventBuilder`/`EventBuilderExt`, and applying minimum validation (sending what the caller constructs).
  - Verbatim quotes:
    > "3. nmp doesn't know what 'remove user from group means', but nmp-nip29 crate does and must provide the group.publish.... group.remove_user.... group.join_request... -- and no, it's not \"additive\" in the sense that we can avoid shipping it during this current effort; it's IN SCOPE."
    *(2026-07-28 21:46 UTC, `digdig` `11308/transcript^48`)*
    > "yes, file both, for sure, and the 9xxx group ops need BDD scenarios for the nmp-nip29 crate, right?"
    *(2026-07-28 22:43 UTC, `digdig` `11308/transcript^62`)*
    > "2. Simple groups should return the event builder. Yes. That should likely be the norm. Mutation is normally desirable until the very last moment where we need to sign the event"
    > "this violates the \"don't over-validate things\" -- if the developer calls it like that just send it to the relay like that --- minimum validation"
    *(2026-08-28 04:23 & 12:57 UTC, `digdig` `1937/transcript^476`, `^731`)*

- **FR-005 (Lenient state-event decoding with `event_id`, `relay_pubkey`, and lossless metadata editing)**: `SimpleGroupMetadata::from_event`, `SimpleGroupAdmins::from_event`, and `SimpleGroupMembers::from_event` MUST decode kinds `39000`, `39001`, and `39002` with a nonempty `d` tag, preserve `event_id` and `relay_pubkey` on every snapshot, skip malformed optional values and `p` tags without verifying signatures/ids/generic bounds, strip empty `""` admin role cells while preserving non-empty role order, decode valid zero-`p`-tag kind-`39001`/`39002` events as `Some` with an empty list, and retain every original kind-`39000` row in `SimpleGroupMetadata.tags` so `edit_metadata(Some(&current))` preserves unknown rows and child order.
  - Verbatim quotes:
    > "and simple groups would be able to provide some form of wrapper so that the events can be mapped like I think fava v1 had some way of mapping a kind 39000 (nip29 metadata event) so that the app can do on the resulting metadata stuff like print(metadata.name)"
    *(2026-09-03 22:04 UTC, `digdig` `1153/transcript^806`)*
    > "the whole point of composition is that these higher level crates compose on the primitives and are SIMPLE! they dont need to reinvent the fucking wheel!!! if an even comes to them that's fucking it, it should be decoded, we are not going to check in this crate \"is this signature fucking valid?\""
    *(2026-08-24 13:37 UTC, `digdig` `1911/transcript^1529`)*
    > "2. yes, keep event id"
    *(2026-12-06, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-006 (Per-relay lazy kind-`39000` metadata reads trusting selected relays)**: `group.metadata(&fava)` MUST return `Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)>` in the handle's supplied relay order (with no group-wide `metadata` read), each query filtering kind `39000` and `#d: [group.id()]` exclusively on its paired relay without consulting routers or checking NIP-11 `self` keys, tracking the single newest matching event per `(relay, group)` by `(created_at, id)`, remaining lazy until `.start()`, and exposing native `LatestSubscription` lifecycle (`live()`, `requests()`, `backfill()`, `close()`, `stop()`).
  - Verbatim quotes:
    > "Q2. A, trust what the group's relays return."
    *(2026-11-09, `digdig` `49113/transcript^517`)*
    > "decisions 1: yes, make all three per-relay (no group-wide metadata)"
    > "3. yes, one event per relay/group"
    > "it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless"
    *(2026-12-06, `docs/EXPLICIT_REQUIREMENTS.md`; changes the 2026-11-09 temporary group-wide metadata read)*

- **FR-007 (Per-relay lazy kind-`39001` admins and kind-`39002` members snapshot reads with lifecycle visibility)**: `group.admins(&fava)` and `group.members(&fava)` MUST return `Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)>` and `Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)>` in the handle's supplied relay order, each query restricted exclusively to its paired relay without NIP-11 gates, selecting the single newest matching event per `(relay, group)` by `(created_at, id)` without unioning multiple signers on one relay, distinguishing present empty state (`Some` with empty `admins`/`members`) from absent state (`None`), exposing native `LatestSubscription` lifecycle/progress visibility (`live()`, `requests()`, `backfill()`, `close()`, `stop()`), and projecting all three per-relay state reads and their reactive lifecycle/progress visibility to Swift via UniFFI with zero polling.
  - Verbatim quotes:
    > "nip29 has special mechanics here though because the 39000 metadata event, for example, is \"replaceable\" but would be signed by different pubkeys, so the app would receive both; I think we can just let it up to apps to navigate divergences here on this stuff; we just surface the different versions each relay provides and let the app navigate it."
    *(2026-07-29 11:10 UTC, `digdig` `11308/transcript^93`)*
    > "Q2. A, trust what the group's relays return."
    *(2026-11-09, `digdig` `49113/transcript^517`)*
    > "decisions 1: yes, make all three per-relay (no group-wide metadata)"
    > "2. yes, keep event id"
    > "3. yes, one event per relay/group"
    > "4. include"
    > "it's ok; we dont need to defend from the relay sending different events for the same group id with different pubkeys; this is a yagni defense -- nip29 already trusts the relay so this is useless"
    *(2026-12-06, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-008 (Handle-owned content subscription with caller-controlled kinds and limit)**: `group.content_subscribe(&fava, configure)` MUST supply a fresh `#h` filter for the group id, delegate kinds, limits, and other filter fields to the caller, restrict the subscription to the group's relays, and return `fava`'s ordinary `SubscribeBuilder`.
  - Verbatim quotes:
    > "perhaps it would be better named to be group.content_subscribe() instead of group.filter()"
    > "the limit its up to the caller to establish..."
    *(2026-11-09, `digdig` `50739/transcript^1331`, `^1358`)*
    > "huh?! requires a limit?! why?! ... no, no hash out -- this is outright WRONG -- remove it"
    *(2026-08-26 12:04 UTC, `docs/specs/protocols.md` L640–645)*

- **FR-009 (Kind-`10009` saved simple-groups list owned by `fava-simple-groups` on `fava-nip51`)**: `fava_simple_groups::List` MUST wrap `fava-nip51::List` for kind `10009`, supporting `add_group`/`remove_group` (`["group", id, relay]`) and `add_relay`/`remove_relay` (`["r", relay]`), keeping unrelated tags and unreadable rows intact; `saved_simple_groups` and `simple_groups_saved_by` MUST retain who saved each group (`(saver_pubkey, SimpleGroup)`).
  - Verbatim quotes:
    > "For example, if I want to view/edit the 10009 kind, the nmp-nip29 crate should be sufficient; just because the kind is defined in nip51 doesn't mean that the conceptual concern is bounded to the nip51 crate -- thoughts?"
    *(2026-08-12 08:45 UTC, `digdig` `17599/transcript^8`)*
    > "one kind that uses lists is kind simple groups lists, kind 10009.
    > so, whenever we're ready for it, we would have a fava-simple-groups that, among implementing nip29 it would implement supporting reading/writing 10009 lists.
    > so maybe it would have something like fava_simple_groups::List::new() that would be built ontop of fava-nip51's primitive ...
    > for example simple group lists is for listing either groups or relays, so fava-simple-groups' list might have .add_relay(\"<relay>\") .add_group(\"<group-id>\", \"<relay>\")"
    *(2026-11-02 11:56 UTC, `digdig` `48997/transcript^572`)*
    > "1. YES / 2. YES / 3. YES / 4. YES / 5. YES" *(confirming saver attribution on kind-10009 group reads)*
    *(2026-08-12 16:00 UTC, `digdig` `17541/transcript^11001`)*

- **FR-010 (Public vs private kind-`10009` list edits follow `fava-nip51` rules)**: Public edits on `fava_simple_groups::List` MUST preserve existing encrypted content byte for byte without requiring `.encrypt(...)`; private edits (`add_private_group`, `remove_private_group`, `add_private_relay`, `remove_private_relay`) MUST work on decrypted lists, preserve unknown encrypted rows, and fail `finalize` as `BuildError::Unencrypted` until `.encrypt(&fava)` runs.
  - Verbatim quotes:
    > "if the app says \"add this tag unecrypted\" we dont fucking need to read whats in the content; we just add the fucking tag and that's it"
    *(2026-08-13 16:16 UTC, `digdig` `17539/transcript^22858`)*
    > "adding/removing shouldn't decrypt anything; the list that comes in from() should be assumed to have the decrypted content right away"
    *(2026-11-06 09:55 UTC, `docs/EXPLICIT_REQUIREMENTS.md` L471)*

- **FR-011 (Reactive attributed composition with OR across bookmarked, admined, and membered groups)**: `simple_groups_saved_by`, `simple_groups_admined_by`, and `simple_groups_membered_by` MUST compose as ordinary `LiveQuery<(PublicKey, SimpleGroup)>` values with OR (`union`) over live people queries (such as `fava.follows(fava.current_pubkey())`), enrich rows with optional metadata via `with_metadata(&fava)` without dropping groups lacking metadata, and produce dynamic content sources via `content_subscriptions(&fava, configure)` for `fava-feed`.
  - Verbatim quotes:
    > "oh, in the readme and in a showcase I want something like \"list of groups {bookmarked,admined} by follows of current pubkey\" as well as a \"feed of groups {bookmarked,admined,membered} of follows of current pubkey\" ... the DSL to make this happen should be relatively good, so let's make sure we have a proper good primitives to express this composition in a nice way"
    *(2026-11-09, `digdig` `50739/transcript^1668`)*
    > "to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those"
    *(2026-11-09 15:39 UTC, `digdig` `50739/transcript^1926`)*

### Key Entities

- **`SimpleGroup`**: Immutable group handle pairing a non-empty `String` id with a non-empty fixed `Vec<RelayUrl>`.
- **`SimpleGroupPublish`**: Trait implemented for `SimpleGroup` and collections of `&SimpleGroup`, taking `impl EventBuilderExt + Into<EventBuilder>` (drafts only), appending missing `h` tags, and returning `fava::PublishBuilder` pinned to those relays.
- **`SimpleGroupMetadata` & `SimpleGroupMetadataEdit`**: Typed kind-`39000` snapshot carrying `event_id`, `relay_pubkey`, decoded metadata fields, and all raw `tags`, plus its kind-`9002` `EventBuilderExt` editor.
- **`SimpleGroupAdmin`, `SimpleGroupAdmins`, & `SimpleGroupMembers`**: Decoded kind-`39001` administrator entry (`pubkey: PublicKey`, ordered non-empty `roles: Vec<String>`), kind-`39001` snapshot (`event_id`, `relay_pubkey`, `admins: Vec<SimpleGroupAdmin>`), and kind-`39002` snapshot (`event_id`, `relay_pubkey`, `members: Vec<PublicKey>`).
- **`SimpleGroupPin`**: Kind-`9010` pin entry (`Event(EventId)` or `Coordinate(Coordinate)`).
- **`List`**: Kind-`10009` `EventBuilderExt` wrapping `fava_nip51::List` for public and encrypted `group` and `r` rows.
- **`SimpleGroupQueries`**: Extension trait on `LiveQuery<(PublicKey, SimpleGroup)>` providing `with_metadata` and `content_subscriptions`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-simple-groups` or encoded in its BDD suite:

- **Kind `9` (chat), kind `11` (thread), kind `1`, kind `1111`, kind `30023` ownership or defaults**: Rejected repeatedly (`10991/transcript^4`, `15847/transcript^209`, `11725/transcript^28`, `1937/transcript^751`). `fava-simple-groups` is strictly kind-blind for content posted into groups.
- **`RelayScope`, `WriteRelays`, `Groups`, `SimpleGroupId`, and `SimpleGroupError` wrappers**: Rejected as unnecessary wrapper types (`17541/transcript^10616`, `9449/transcript^10`, `1911/transcript^1998`, `1117/transcript^368`, `1193/transcript^503`). Use plain `SimpleGroup*` names, plain relay arrays, and existing errors (`ParseError`).
- **`group_discovery_demand`, `events_in` batching helper, and `EventBuilder::simple_group(...)` extension**: Killed/superseded by ordinary `LiveQuery` composition (`11308/transcript^102`), handle-owned `content_subscribe` (`50739/transcript^1263`, `^1331`), and `group.publish(&fava, draft)` (`49113/transcript^517`).
- **Live-changing relay sets on a group handle**: Explicitly removed 2026-09-17 (`1193/transcript^336`, `^360`). Every `SimpleGroup` holds a fixed relay array.
- **NIP-29 `previous` tags**: Explicitly skipped for now 2026-09-07 (`docs/specs/protocols.md` L773).
- **NIP-11 `self` author gate for group state events**: Explicitly declined 2026-11-09 (`49113/transcript^517` Q2: "A, trust what the group's relays return").
- **Signature/id verification, tag-count/byte-size limits, query caps, or empty-input refusals**: Rejected as SRP violations and over-validation (`1911/transcript^1517`–`^1558`, `^6933`–`^6936`, `1937/transcript^731`).
- **Group-wide `SimpleGroup::metadata`, flattened item-set `admins`/`members` reads, and single-relay multi-signer unioning**: Removed cleanly on 2026-12-06 (`docs/EXPLICIT_REQUIREMENTS.md`); all three state reads are per-relay `LatestQuery` snapshots selecting the single newest event per `(relay, group)` per state kind.
- **Bare `Group` or `"Evidence"` symbol naming**: Replaced cleanly with `SimpleGroup*` (`1630/transcript^15`, `^1956`, `docs/EXPLICIT_REQUIREMENTS.md`).
- **Coupling `fava` core to `fava-simple-groups`**: Rejected 2026-08-29 (`docs/specs/boundaries.md` L263) and reaffirmed 2026-11-09 (`49113/transcript^517`: "no need to change fava.* with simple groups functions").

---

## Known Gaps & Underdefined Details *(Not Yet Fixed in `src/`)*

Items 1–5 from **Plan `011`** (`specs/011-simple-groups-and-nip51-correctness/spec.md`)—`private`/`public` and `closed`/`open` metadata toggles, `fava-nip51::matches` + canonical `RelayUrl` list matching, `private_groups()`/`private_relays()` `Option` accessors, `#p` wire pushdown, and stripping empty `""` admin roles—are now fixed and verified by unit/composition tests. Remaining deferred or agent-chosen items:

1. **Deferred per-relay metadata version retention**: Deferred by Pablo on 2026-11-09 (`50739/transcript^428`, `^805`) and documented in `docs/notes/relay-specific-current-versions.md`; currently `fava-events` keeps one global winner per `(kind, author, d)`.
2. **Unprobed NIP-29 extensions & undecoded state kinds**: `restricted`/`hidden` clear markers and kind-`9007` `create_group` subgroup `parent` stay deferred pending live relay verification (Plan `011` `FR-008`); constants for kinds `39003` (roles), `39004` (participants), and `39005` (pins) exist without dedicated decoders yet.
3. **Agent-chosen details covered by unit tests (not BDD)**: Multi-group slice/array/vec `SimpleGroupPublish` receiver syntax (`docs/specs/protocols.md` A13), `ParseError` reuse (`A11`), and `BuildError::Refused` on private edits of undecrypted lists (`crates/fava-simple-groups/src/tests.rs`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-011`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-simple-groups/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unapproved validations, or out-of-crate responsibilities (such as kind-`9` ownership or `RelayScope` wrappers).
- **SC-003**: `fava-simple-groups` retains zero content-kind ownership in `src/` and `fava` core retains zero awareness of `fava-simple-groups`.
- **SC-004**: `cargo test -p fava-simple-groups --test bdd` passes cleanly with all `management.feature` and newly added feature scenarios green.
