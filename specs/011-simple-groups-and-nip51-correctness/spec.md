# Feature Specification: Simple Groups and NIP-51 Correctness

- **Feature Branch**: `011-simple-groups-and-nip51-correctness`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Input**: [NMP vs `fava2` Audit](../../docs/notes/nmp-audit/README.md) (Plan `011`)

## Problem & Goal

`fava-simple-groups` and `fava-nip51` already provide a clean, composable NIP-29 and NIP-51 foundation without startup materializers or custom error enums, but six concrete protocol and correctness bugs remain across metadata editing, list-item matching, private-item visibility, relay URL normalization, wire filter pushdown, and admin-role decoding:

1. **Incomplete boolean flag transitions in `SimpleGroupMetadataEdit` (`fava-simple-groups`)**: Calling `.private(false)` or `.closed(false)` omits the tag instead of emitting `["public"]` or `["open"]` (required by NIP-29 / `relay29` kind-9002 handlers to clear `private`/`closed`), and calling `.private(true)` on metadata carrying `["public"]` leaves both `["public"]` and `["private"]` in the same event (identically `["open"]` alongside `["closed"]`).
2. **Symmetric-prefix and differing-relay-hint bugs in `fava-nip51::matches` (`fava-nip51`)**: The current rule `item.starts_with(tag) || (item.len() > 1 && tag.starts_with(item))` fails in two directions:
   - A malformed 2-cell row `["group", "pizza"]` matches valid 3-cell `["group", "pizza", "wss://pizza.example"]`, causing `add_group` to silently skip adding the valid row and `remove_group` to silently delete the malformed row.
   - Two single-letter reference tags with differing relay hints (such as `["e", id, "wss://a"]` and `["e", id, "wss://b"]`, or `["p", pk, "wss://a"]` and `["p", pk, "wss://b"]`) match neither way, causing `add_item` to append duplicates and `remove_item` to leave the existing row behind.
3. **Trailing-slash and case-sensitive relay matching in `fava-simple-groups::List` (`fava-simple-groups`)**: `list.rs` passes `relay.as_str()` (which preserves trailing slashes) into string-based tag matching, so an existing `["group", "pizza", "wss://pizza.example/"]` or `["r", "WSS://Pizza.Example/"]` row causes `add_group`/`add_relay` to append duplicates and `remove_group`/`remove_relay` to miss the existing row even though `RelayUrl::eq` considers them equal.
4. **Flattening unknown `private_items()` `None` into `[]` in `fava-simple-groups::List` (`fava-simple-groups`)**: `List::rows()` flattens `self.0.private_items()` (`None` on an undecrypted event) into empty iteration and provides no accessor to distinguish *"private items are unknown"* from *"there are no private items"*, violating `docs/specs/nip51.md` A9.
5. **Missing `#p` wire pushdown in `simple_groups_admined_by` / `simple_groups_membered_by` (`fava-simple-groups`)**: `state_groups_on` subscribes to every kind-39001 or kind-39002 event on each supplied group host with no `#p` filter and filters entirely client-side.
6. **Retaining empty `""` admin role strings (`fava-simple-groups`)**: `reads.rs:116` copies `tag.as_slice()[2..]` verbatim, keeping empty `""` entries from rows like `["p", hex, ""]`.

This plan fixes all six items in one pragmatically small, independently landable change scoped to `fava-nip51` and `fava-simple-groups` (plus in-repo REPL binding/showcase updates for the `List` read accessors per Constitution Principle V). Probing deployed Croissant for `restricted`/`hidden` clear markers and kind-9007 `create_group` subgroup `parent` is explicitly kept out of `011` until verified against the live binary (`examples/fava-groups/relay/README.md`).

## User Scenarios & Testing

### User Story 1 — Toggle `private`/`public` and `closed`/`open` Cleanly in `SimpleGroupMetadataEdit` (Priority: P1)

A group administrator edits existing kind-39000 group metadata to switch a group between `private` and `public`, or between `closed` and `open`, and publishes a kind-9002 event that explicitly sets the chosen flag without ever emitting contradictory tag pairs.

**Why this priority**: Without `["public"]` / `["open"]`, NIP-29 relays ignore attempts to clear `private` or `closed`, and emitting both `["public"]` and `["private"]` produces ambiguous metadata edits.

**Independent Test**: Construct kind-39000 metadata carrying `["private"]`, `["public"]`, `["closed"]`, and `["open"]`; exercise every transition (`private(false)`, `private(true)`, `closed(false)`, `closed(true)`) on both `Some(&metadata)` and `None`, and verify the exact tags on the finalized kind-9002 event.

**Acceptance Scenarios**:

1. **Given** current metadata carrying `["private"]`, **When** the admin calls `.edit_metadata(Some(&metadata)).private(false)`, **Then** `["private"]` is removed and `["public"]` is emitted.
2. **Given** current metadata carrying `["public"]`, **When** the admin calls `.edit_metadata(Some(&metadata)).private(true)`, **Then** `["public"]` is removed and `["private"]` is emitted (never both).
3. **Given** current metadata carrying `["closed"]`, **When** the admin calls `.edit_metadata(Some(&metadata)).closed(false)`, **Then** `["closed"]` is removed and `["open"]` is emitted.
4. **Given** current metadata carrying `["open"]`, **When** the admin calls `.edit_metadata(Some(&metadata)).closed(true)`, **Then** `["open"]` is removed and `["closed"]` is emitted (never both).
5. **Given** `edit_metadata(None)`, **When** the admin calls `.private(false).closed(false)`, **Then** both `["public"]` and `["open"]` are emitted without disturbing `h` or other fields.

---

### User Story 2 — Correct NIP-51 Tag Matching and Canonical Relay URL Matching in Lists (Priority: P1)

An app edits generic `fava-nip51::List` events (carrying `e`/`p`/`a` tags with varying relay hints or multi-cell custom tags) and `fava-simple-groups::List` events (carrying `group` and `r` tags with varying relay URL spellings or malformed rows). Adding an existing item never appends duplicates, removing an existing item always removes equivalent spellings, and malformed shorter rows never block valid additions or get silently deleted.

**Why this priority**: Duplicate rows, undeletable items, and silently blocked additions directly corrupt user-saved NIP-51 and kind-10009 lists.

**Independent Test**: Run pure unit tests in `fava-nip51` and `fava-simple-groups` covering single-letter differing relay hints, multi-cell shorter malformed rows, trailing-slash and uppercase-host relay URLs, and both public and encrypted list sections.

**Acceptance Scenarios**:

1. **Given** a `fava-nip51::List` containing `["e", id, "wss://a"]`, **When** `add_item(["e", id, "wss://b"])` is called, **Then** no duplicate `e` row is appended; **When** `remove_item(["e", id, "wss://b"])` is called, **Then** `["e", id, "wss://a"]` is removed (and identically for `p`, `a`, and private items).
2. **Given** a `fava-nip51::List` containing a malformed 2-cell row `["group", "pizza"]`, **When** `add_item(["group", "pizza", "wss://pizza.example"])` is called, **Then** the valid 3-cell row IS added alongside the malformed row; **When** `remove_item(["group", "pizza", "wss://pizza.example"])` is called, **Then** the malformed 2-cell row is left untouched.
3. **Given** a `fava-simple-groups::List` containing `["group", "pizza", "wss://pizza.example/", "Pizza Lovers"]` or `["group", "pizza", "WSS://Pizza.Example/"]` (in either public tags or encrypted rows), **When** `add_group` is called with `SimpleGroup::new("pizza", ["wss://pizza.example"])`, **Then** no duplicate row is added and the existing row (with its group name) is preserved; **When** `remove_group` / `remove_private_group` is called, **Then** the matching row is removed.
4. **Given** a `fava-simple-groups::List` containing `["r", "wss://browser.example/"]` or `["r", "WSS://Browser.Example/"]` (public or private), **When** `add_relay` / `remove_relay` / `add_private_relay` / `remove_private_relay` is called with `RelayUrl::parse("wss://browser.example")`, **Then** equivalent URLs match without duplication and remove cleanly.
5. **Given** a new row added via `add_group` / `add_relay` (public or private) from a `RelayUrl` with a redundant root trailing slash (`"wss://pizza.example/"`), **Then** the written tag uses the normalized canonical relay string (`"wss://pizza.example"`).

---

### User Story 3 — Distinguish Unknown Private Items from Empty Private Items in `fava-simple-groups::List` (Priority: P1)

An app inspects a `fava-simple-groups::List` constructed from either an undecrypted kind-10009 `Event` (carrying non-empty ciphertext) or a `Decrypted` event. It can read public groups/relays unconditionally and read encrypted groups/relays as `Option<Vec<...>>`, receiving `None` whenever encrypted content is unknown instead of silently treating unknown private content as empty.

**Why this priority**: Directly enforces `docs/specs/nip51.md` A9 (*"never reports 'no private items' when it does not know"*) and gives UIs truthful separation between public and private list entries.

**Independent Test**: Construct `fava_simple_groups::List` from (a) `List::new()`, (b) an undecrypted `Event` with empty content, (c) an undecrypted `Event` with ciphertext content, (d) a `Decrypted` event with valid JSON array rows, and (e) a `Decrypted` event with non-array plaintext; verify `groups()`, `private_groups()`, `relays()`, and `private_relays()` in all five cases.

**Acceptance Scenarios**:

1. **Given** `List::from(&undecrypted_event)` where `event.content` is non-empty ciphertext, **When** the caller reads the list, **Then** `groups()` and `relays()` return the public entries, while `private_groups()` and `private_relays()` return `None`.
2. **Given** `List::from(&undecrypted_event)` where `event.content` is empty `""` (or `List::new()`), **When** the caller reads the list, **Then** `private_groups()` returns `Some(vec![])` and `private_relays()` returns `Some(vec![])`.
3. **Given** `List::from(&decrypted)` with both public and encrypted group/relay entries, **When** the caller reads the list, **Then** `groups()` / `relays()` return only the public entries and `private_groups()` / `private_relays()` return `Some(...)` containing the encrypted entries.
4. **Given** `List::from(&decrypted)` whose plaintext is not a JSON array, **When** the caller reads the list, **Then** `private_groups()` and `private_relays()` return `None`.

---

### User Story 4 — Push `#p` Filters Down to Group Hosts and Ignore Empty Admin Roles (Priority: P2)

An app discovers groups administered or joined by a live set of followed users (`simple_groups_admined_by`, `simple_groups_membered_by`) on explicit group hosts without pulling every group's roster from those hosts over the wire, and decodes kind-39001 admin rows without bogus empty `""` role strings.

**Why this priority**: On real NIP-29 relays hosting hundreds or thousands of groups, unfiltered `{"kinds":[39001]}` / `{"kinds":[39002]}` subscriptions download the entire relay's roster state; pushing `#p` to the wire avoids unnecessary bandwidth while keeping live discovery and semijoin behavior intact.

**Independent Test**:
1. Against `fava-transport-mock`, run `simple_groups_admined_by` and `simple_groups_membered_by` with static keys, reactive `Live<BTreeSet<PublicKey>>`, and composed `fava.follows(fava.current_pubkey())` under `.on_relays([discovery])`; inspect `transport.reqs()` to verify every host `REQ` carries `#p` for the selected people while the `follows` query still runs on `discovery` (never scoped to the group host) and unrelated `p` entries in a returned roster event are still filtered out by the semijoin.
2. Decode a kind-39001 event carrying `["p", hex, ""]` and `["p", hex, "", "moderator", ""]` via `SimpleGroup::admins`; verify empty `""` roles are stripped.

**Acceptance Scenarios**:

1. **Given** `simple_groups_admined_by(&fava, people, [host])` where `people` contains `{x}`, **When** started, **Then** the `REQ` sent to `host` contains `kinds: [39001]` and `#p: [x]` (and never sends an unfiltered `kinds: [39001]` request).
2. **Given** a kind-39001 event on `host` naming `p = [x, y, z]` while `people` is `{x}`, **When** returned by `host`, **Then** only `(x, group)` is emitted (not `y` or `z`), and when `people` switches to `{y}`, `#p` updates to `[y]` and the output updates to `(y, group)`.
3. **Given** `people = fava.follows(fava.current_pubkey())` composed into `bookmarked.union(admins).union(members).on_relays([discovery])`, **When** started, **Then** `people` runs once in the outer `discovery` context (not scoped to `only_on_relays([host])`), no `REQ` goes to `host` while `people` is empty, and once `follows` arrives, `host` receives `#p` with the followed keys.
4. **Given** a kind-39001 event with `["p", alice, ""]` and `["p", bob, "", "moderator", ""]`, **When** decoded via `SimpleGroup::admins`, **Then** `alice` has `roles == []` and `bob` has `roles == ["moderator"]`.

---

### Edge Cases

- **Stray 1-cell tags in `fava-nip51`**: A bare tag such as `["p"]` or `["group"]` matches only an identical 1-cell tag, never blocking valid adds or being removed by valid removals (preserving existing test `a_row_that_is_only_a_tag_name_matches_no_item`).
- **Private edits on unknown private content**: Predicate-based private edit helpers (`add_private_item_matching` / `remove_private_items_matching`) must refuse through `EventBuilderExt::refuse(UNKNOWN_PRIVATE_ITEMS)` identically to `add_private_item` / `remove_private_item` when `self.private` is `None`.
- **Same group ID on two different relays**: `["group", "pizza", "wss://pizza.example", "Pizza Lovers"]` and `["group", "pizza", "wss://mirror.example"]` must remain distinct and never match each other.
- **Non-root relay URL paths**: Canonicalizing `"wss://pizza.example/"` strips the redundant root slash to `"wss://pizza.example"`, while preserving any path component where removing a trailing slash changes `RelayUrl` equality.
- **Empty `people` set in `simple_groups_admined_by` / `simple_groups_membered_by`**: Produces `#p: []` (`matches_nothing() == true`), emitting zero wire `REQ`s to group hosts until `people` becomes non-empty.
- **Unprobed NIP-29 extensions**: `restricted`, `hidden`, `livekit` in `SimpleGroupMetadataEdit` and kind-9007 `create_group` subgroup `parent` stay unchanged pending live Croissant verification.

## Requirements

### Functional Requirements

- **FR-001**: Update `SimpleGroupMetadataEdit::private` and `SimpleGroupMetadataEdit::closed` in `fava-simple-groups` to emit `["private"]` / `["public"]` and `["closed"]` / `["open"]` respectively, stripping both the positive and opposing marker tags on every call.
- **FR-002**: Fix `fava-nip51::matches(item, tag)` so that:
  - Tags of length `<= 1` match only identical tags (`item == tag`).
  - Single-letter NIP-01 tags (`tag.single_letter_tag().is_some()`, length `>= 2`) match on tag name and primary value (`item[..2] == tag[..2]`), ignoring differing optional hints in cells `2+`.
  - Multi-letter tags (length `>= 2`) use one-way prefix matching (`item.starts_with(tag)`), so shorter malformed rows never match longer valid tags while longer rows with trailing metadata (such as a group display name) still match.
- **FR-003**: Add predicate-based item matching helpers on `fava_nip51::List` (`add_item_matching`, `remove_items_matching`, `add_private_item_matching`, `remove_private_items_matching`) so typed list crates can apply canonical domain equality across both public and encrypted sections while preserving `fava-nip51`'s kind-blind, tag-name-blind boundary and `UNKNOWN_PRIVATE_ITEMS` refusal contract.
- **FR-004**: Update `fava-simple-groups::List` (`add_group`, `remove_group`, `add_private_group`, `remove_private_group`, `add_relay`, `remove_relay`, `add_private_relay`, `remove_private_relay`) to match existing rows by parsed `RelayUrl` equality (via `fava_nip51::List`'s predicate helpers) and write canonical relay URLs without redundant root trailing slashes.
- **FR-005**: Update `fava-simple-groups::List` read accessors so `groups(&self) -> Vec<SimpleGroup>` and `relays(&self) -> Vec<RelayUrl>` read public rows only, and add `private_groups(&self) -> Option<Vec<SimpleGroup>>` and `private_relays(&self) -> Option<Vec<RelayUrl>>` returning `None` whenever encrypted rows are unknown (`docs/specs/nip51.md` A9). Update in-repo REPL bindings and showcases in the same change.
- **FR-006**: Push `#p` filtering down to the wire in `simple_groups_admined_by` and `simple_groups_membered_by` (`crates/fava-simple-groups/src/composition.rs`) via `Filter::new().kinds(kind).pubkeys(people)` while retaining `.intersect_by(people, |(person, _)| *person)` and preserving outer discovery-context lexical binding reuse (requiring `people: impl Values<PublicKey> + Clone`, with zero edits to `fava`).
- **FR-007**: Filter empty `""` strings out of `SimpleGroupAdmin.roles` in `crates/fava-simple-groups/src/reads.rs`.
- **FR-008**: Keep `restricted`/`hidden` clearing tags and kind-9007 `create_group` subgroup `parent` out of scope pending a live Croissant probe.
- **FR-009**: Update `crates/fava-nip51/README.md`, `crates/fava-simple-groups/README.md`, `docs/specs/nip51.md` (A3), `docs/specs/protocols.md`, and `docs/notes/simple-group-composition.md` to match the updated behavior.

## Success Criteria

- **SC-001**: `fava-simple-groups` unit tests prove `private(false)` -> `["public"]`, `closed(false)` -> `["open"]`, and toggling in either direction never leaves contradictory marker pairs.
- **SC-002**: `fava-nip51` unit tests prove differing relay hints (`["e", id, "wss://a"]` vs `["e", id, "wss://b"]`) deduplicate and remove cleanly in both public and private sections, malformed 2-cell `["group", "pizza"]` neither blocks `add_item` nor gets removed by `remove_item`, and 1-cell bare tags remain unaffected.
- **SC-003**: `fava-simple-groups` unit tests prove trailing-slash and uppercase-host relay URLs match and remove cleanly in both public and private `group`/`r` rows, and `private_groups()` / `private_relays()` return `None` on undecrypted ciphertext and `Some(...)` on empty or decrypted lists.
- **SC-004**: `fava-simple-groups` composition tests prove every host `REQ` carries `#p` matching the live `people` set, zero `REQ`s fire while `people` is empty, `people` stays bound to the outer discovery context (never scoped to group hosts), and unrelated `p` tags in returned roster events remain excluded.
- **SC-005**: `fava-simple-groups` read tests prove empty `""` admin roles are stripped while non-empty roles preserve order.
- **SC-006**: All tests, doctests, and REPL scripts for `fava-nip51`, `fava-simple-groups`, `fava-follows`, `fava-blossom`, and `examples/fava-repl` pass cleanly under `tools/bazelw test` and `cargo test`.
