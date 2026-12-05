# Research & Design Decisions: Simple Groups and NIP-51 Correctness

## 1. `SimpleGroupMetadataEdit` Boolean Flag Pairs (`private`/`public`, `closed`/`open`)

- **Baseline code verified**:
  - `crates/fava-simple-groups/src/metadata.rs:120-138, 167-173`: `private(false)` and `closed(false)` call `self.flag(name, false)` which only strips `row.kind() != name` and emits nothing; `private(true)` strips only `"private"`, leaving any existing `"public"` tag in place (identically `"open"` + `"closed"`).
  - `crates/fava-simple-groups/src/tests.rs:187-205` currently asserts neither `["private"]` nor `["public"]` appears after `.private(false)`.
  - Verified against `relay29` (`nmp/crates/nmp-nip29/src/operations.rs:156-214`): kind-9002 handlers require `["public"]` to clear `private` and `["open"]` to clear `closed`.
- **Decision**: Add a private `toggle(self, when_true: &str, when_false: &str, value: bool) -> Self` helper in `SimpleGroupMetadataEdit` that strips both `when_true` and `when_false` and appends `Tag::custom(chosen, [] as [&str; 0])`. Route `private` through `toggle("private", "public", value)` and `closed` through `toggle("closed", "open", value)`.
- **Explicit deferral**: Keep `restricted`, `hidden`, and `livekit` on `self.flag(...)` and keep `create_group(&self)` unchanged (no kind-9007 `["parent", id]` yet) until the deployed Croissant binary (`examples/fava-groups/relay/README.md:11-12`) is probed live for its exact kind-9002 `unrestricted`/`visible` and kind-9007 `parent` handling.

## 2. `fava-nip51::matches` Rule & Predicate Helpers

- **Baseline code verified**:
  - `crates/fava-nip51/src/lib.rs:188-191`:
    ```rust
    fn matches(item: &Tag, tag: &Tag) -> bool {
        let (item, tag) = (item.as_slice(), tag.as_slice());
        item.starts_with(tag) || (item.len() > 1 && tag.starts_with(item))
    }
    ```
  - All existing in-repo callers of `fava-nip51`: `fava-follows` (`Tag::public_key(key)`), `fava-simple-groups` (`["group", id, relay]`, `["r", relay]`), and `fava-blossom` (`["server", url]`, which had to work around string-only matching by scanning `event_builder().tags()` and calling `remove_item` per matching tag at `crates/fava-blossom/src/server_list.rs:80-108`).
- **Root cause of both bugs**:
  - **Bug A (malformed 2-cell prefix)**: `item.len() > 1 && tag.starts_with(item)` was originally written only so `add_item(["p", pk]).add_item(["p", pk, "wss://hint"])` would deduplicate. On multi-cell tags such as `["group", id, relay]`, it falsely treats a malformed 2-cell `["group", "pizza"]` as matching a valid 3-cell `["group", "pizza", "wss://pizza.example"]`.
  - **Bug B (differing relay hints)**: When `item = ["e", id, "wss://a"]` and `tag = ["e", id, "wss://b"]`, neither slice starts with the other, so `add_item` appends a duplicate and `remove_item` fails to remove the row.
- **Decision (two complementary pieces)**:
  1. **Tighten `fava_nip51::matches(item, tag)`**:
     ```rust
     fn matches(item: &Tag, tag: &Tag) -> bool {
         let (item_cells, tag_cells) = (item.as_slice(), tag.as_slice());
         if item_cells.len() <= 1 || tag_cells.len() <= 1 {
             return item_cells == tag_cells;
         }
         if tag.single_letter_tag().is_some() {
             item_cells[..2] == tag_cells[..2]
         } else {
             item_cells.starts_with(tag_cells)
         }
     }
     ```
     - Preserves `docs/specs/nip51.md` A1: `fava-nip51` names zero specific tag names, delegating NIP-01's single-letter tag check to `fava_primitives::Tag::single_letter_tag()`.
     - Single-letter tags (`p`, `e`, `a`, `t`, `r`, etc.): cells `[0..2]` are the identity (`[name, value]`); cells `[2..]` are optional hints/petnames/markers. Fixes Bug B AND keeps `["p", pk]` matching `["p", pk, "wss://hint"]` in both directions.
     - Multi-letter tags (`group`, `server`, `word`, etc.): one-way `item.starts_with(tag)` so `["group", "pizza", "wss://pizza.example", "Pizza Lovers"]` matches `["group", "pizza", "wss://pizza.example"]`, while malformed 2-cell `["group", "pizza"]` does NOT match (fixing Bug A).
     - Length `<= 1` tags (`["p"]`, `["group"]`): exact match only, preserving existing test `a_row_that_is_only_a_tag_name_matches_no_item`.
  2. **Add predicate helpers on `fava_nip51::List`**:
     - `add_item_matching(self, tag: Tag, matches: impl FnMut(&Tag) -> bool) -> Self`
     - `remove_items_matching(self, matches: impl FnMut(&Tag) -> bool) -> Self`
     - `add_private_item_matching(self, tag: Tag, matches: impl FnMut(&Tag) -> bool) -> Self`
     - `remove_private_items_matching(self, matches: impl FnMut(&Tag) -> bool) -> Self`
     - `add_item`/`remove_item`/`add_private_item`/`remove_private_item` become 1-line delegates to these four methods—zero duplicated code, and private edits still flow through `self.edit_private(...)` so unknown private content refuses via `UNKNOWN_PRIVATE_ITEMS` identically.
- **Why predicate helpers are needed in addition to fixing `matches`**:
  - An existing kind-10009 event written by another client may hold `["group", "pizza", "wss://pizza.example/"]` or `["r", "WSS://Pizza.Example/"]` in its public tags OR encrypted JSON array. Normalizing only the newly constructed `Tag` cannot match an unnormalized existing row under raw string equality. Predicate helpers let `fava-simple-groups` (and future typed lists like `fava-bookmarks` or `fava-blossom`) apply domain equality (`RelayUrl::parse(raw).ok() == Some(relay)`) identically across public and encrypted sections.

## 3. Canonical `RelayUrl` Normalization in `fava-simple-groups/src/list.rs`

- **Baseline code verified**:
  - `crates/fava-primitives/src/relay_url.rs:45-59`: `RelayUrl::eq` compares `self.url == other.url` (normalizing trailing slashes, host case, and default ports), while `RelayUrl::as_str()` preserves `trailing_slash`.
  - `crates/fava-simple-groups/src/list.rs:133-139`: `group_tag` and `relay_tag` emit `relay.as_str()` verbatim.
- **Decision**:
  - Match existing rows semantically via `RelayUrl::parse`:
    - `matches_group_row(tag, id, relay)`: `row[0] == "group" && row[1] == id && RelayUrl::parse(row[2]).ok().as_ref() == Some(relay)`.
    - `matches_relay_row(tag, relay)`: `row[0] == "r" && RelayUrl::parse(row[1]).ok().as_ref() == Some(relay)`.
  - Emit canonical relay strings when adding new rows:
    ```rust
    fn canonical_relay(relay: &RelayUrl) -> &str {
        let raw = relay.as_str();
        raw.strip_suffix('/')
            .filter(|trimmed| RelayUrl::parse(trimmed).ok().as_ref() == Some(relay))
            .unwrap_or(raw)
    }
    ```
    This strips redundant root trailing slashes (`"wss://pizza.example/"` -> `"wss://pizza.example"`) while never corrupting a non-root path if trimming changes URL equality.

## 4. Preserving `Option` for Unknown Private Items in `fava-simple-groups::List`

- **Baseline code verified**:
  - `crates/fava-simple-groups/src/list.rs:8, 74-96`: `List` privately wraps `fava_nip51::List` and merges public + `private_items().into_iter().flatten()` inside `rows()`, exposing only `groups(&self) -> Vec<SimpleGroup>` and `relays(&self) -> Vec<RelayUrl>`.
  - `docs/specs/nip51.md:204-207` (A9): *"`List::private_items()` is synchronous and returns the encrypted items as `Option<Vec<Tag>>` under A5: `None` when they are unknown, so it never reports 'no private items' when it does not know."*
  - Verified all in-repo callers: `crates/fava-simple-groups/src/tests.rs`, `crates/fava-simple-groups/README.md`, `examples/fava-repl/modules/fava_simple_groups/lists.rs`, and `examples/fava-repl/showcase/simple-groups-management/simple-groups-management.fava` (not exposed in `crates/fava-simple-groups/src/uniffi.rs`).
- **Decision**:
  - Split public and encrypted accessors cleanly to mirror `fava_nip51::List` and `fava_simple_groups::List`'s own write methods (`add_group`/`add_private_group`, `add_relay`/`add_private_relay`):
    - `groups(&self) -> Vec<SimpleGroup>` — public rows only (`self.0.tags()`).
    - `private_groups(&self) -> Option<Vec<SimpleGroup>>` — encrypted rows (`None` when `self.0.private_items()` is `None`).
    - `relays(&self) -> Vec<RelayUrl>` — public `r` rows only (`self.0.tags()`).
    - `private_relays(&self) -> Option<Vec<RelayUrl>>` — encrypted `r` rows (`None` when `self.0.private_items()` is `None`).
  - Delete `List::rows()`. Update `examples/fava-repl/modules/fava_simple_groups/lists.rs` and `simple-groups-management.fava` in the same change per Constitution Principle V.
- **Alternatives considered**:
  - Keeping `groups()` flattening public+known and adding only `has_private_content() -> bool`: rejected because `groups()` would still silently drop unknown private entries when called on an undecrypted event and callers would still have no way to distinguish public vs private groups in UI.

## 5. `#p` Wire Pushdown in `simple_groups_admined_by` / `simple_groups_membered_by`

- **Baseline code verified**:
  - `crates/fava-simple-groups/src/composition.rs:12-48`: `state_groups_on` builds `fava.subscribe(Filter::new().kinds(kind)).only_on_relays([host])` with no `#p`, then applies `.intersect_by(people, |(person, _)| *person)`.
  - `docs/notes/simple-group-composition.md:118-119`: explicitly flags `#p` pushdown as a planned follow-up that *"must retain the independent semijoin and discovery context."*
  - Verified `crates/fava/src/live_query/compose.rs:169-190`: `LiveQuery::intersect_by` **already** binds `keys` (`people`) first in the outer discovery context `space`, then starts the receiver (`self`) in `left_space = space.child_with_bindings(effective, Arc::clone(&keys.bindings))`!
  - Verified `crates/fava/src/live_query.rs:199-225, 528-534` and `crates/fava/src/lib.rs:842-852`: when each per-host `fava.subscribe(filter.clone()).only_on_relays([host]).flat_map(...)` starts inside `left_space`, `filter::fold` calls `nested.started(&people_query)`, which hits `self.bound.get(key)` and reuses the outer discovery-bound `people` query—never re-starting `people` under `only_on_relays([host])`!
  - Verified every `Values<PublicKey>` implementation in `crates/fava/src/values.rs` and `examples/fava-repl/src/convert.rs:348`: `PublicKey`, `Option<PublicKey>`, `BTreeSet<PublicKey>`, `Live<A>`, `LiveQuery<PublicKey>`, `[T; N]`, `Vec<T>`, and tuples all implement `Clone`.
- **Decision**:
  - Add `+ Clone` to `people: impl Values<PublicKey> + Clone` on `simple_groups_admined_by` and `simple_groups_membered_by`.
  - Pass `people.clone()` into `state_groups_on`, build `let filter = Filter::new().kinds(kind).pubkeys(people);`, and subscribe each host with `fava.subscribe(filter.clone()).only_on_relays([host])`.
  - Keep `.intersect_by(people, |(person, _)| *person)` as the outer operation so:
    1. `people` is bound first in the outer discovery context before any host's `only_on_relays([host])` runs.
    2. Unrelated `p` tags inside a returned kind-39001/39002 roster event (which lists all admins/members of the group) are still excluded from the emitted `(PublicKey, SimpleGroup)` rows.
    3. Switching `people` from `{x}` to `{y}` while a state event naming `[x, y, z]` stays selected updates the output immediately.
  - Zero edits to `fava` are needed. (If a non-`Clone` `Values` impl is ever introduced later, `fava` can make `FieldValue<V>` implement `Clone + Values<V>` as a separate 5-line change.)

## 6. Empty `""` Admin Roles in `crates/fava-simple-groups/src/reads.rs`

- **Baseline code verified**: `crates/fava-simple-groups/src/reads.rs:116` copies `tag.as_slice()[2..].to_vec()`, retaining empty strings from `["p", hex, ""]`.
- **Decision**: Filter `.iter().filter(|role| !role.is_empty()).cloned().collect()`. Non-empty roles preserve order; `["p", hex, ""]` decodes to `roles: []`.
