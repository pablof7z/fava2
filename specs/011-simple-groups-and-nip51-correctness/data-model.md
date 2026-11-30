# Data Model: Simple Groups and NIP-51 Correctness

No new types or wire schemas are introduced. All updates refine existing methods and matching semantics in `fava-nip51` and `fava-simple-groups`.

## 1. `fava-nip51::List` (`crates/fava-nip51/src/lib.rs`)

### Matching Rule (`matches(item: &Tag, tag: &Tag) -> bool`)

| `item` | `tag` | Matches? | Reason |
|---|---|---|---|
| `["p"]` | `["p", pk]` | No | Length `<= 1` matches only identical tags |
| `["p", pk]` | `["p", pk, "wss://hint"]` | Yes | Single-letter tag (`p`): compare `[..2]` |
| `["p", pk, "wss://hint"]` | `["p", pk]` | Yes | Single-letter tag (`p`): compare `[..2]` |
| `["e", id, "wss://a"]` | `["e", id, "wss://b"]` | Yes | Single-letter tag (`e`): compare `[..2]` |
| `["a", coord, "wss://a"]` | `["a", coord, "wss://b"]` | Yes | Single-letter tag (`a`): compare `[..2]` |
| `["group", "pizza"]` | `["group", "pizza", "wss://a"]` | No | Multi-letter tag: one-way `item.starts_with(tag)` |
| `["group", "pizza", "wss://a", "Name"]` | `["group", "pizza", "wss://a"]` | Yes | Multi-letter tag: `item.starts_with(tag)` |
| `["group", "pizza", "wss://b"]` | `["group", "pizza", "wss://a"]` | No | Different cell 2 |

### Added Predicate Methods on `fava_nip51::List`

```rust
impl List {
    /// Adds `tag` to the public items unless any existing tag satisfies `matches`.
    pub fn add_item_matching(self, tag: Tag, matches: impl FnMut(&Tag) -> bool) -> Self;

    /// Removes every public item satisfying `matches`. The content is not touched.
    pub fn remove_items_matching(self, matches: impl FnMut(&Tag) -> bool) -> Self;

    /// Adds `tag` to the encrypted items unless any existing decrypted tag satisfies `matches`.
    /// Refuses via `UNKNOWN_PRIVATE_ITEMS` when encrypted items are unknown.
    pub fn add_private_item_matching(self, tag: Tag, matches: impl FnMut(&Tag) -> bool) -> Self;

    /// Removes every encrypted item satisfying `matches`.
    /// Refuses via `UNKNOWN_PRIVATE_ITEMS` when encrypted items are unknown.
    pub fn remove_private_items_matching(self, matches: impl FnMut(&Tag) -> bool) -> Self;
}
```

Existing `add_item`, `remove_item`, `add_private_item`, and `remove_private_item` keep their exact signatures and delegate to these four methods with `|item| matches(item, &tag)`.

## 2. `fava-simple-groups::SimpleGroupMetadataEdit` (`crates/fava-simple-groups/src/metadata.rs`)

### Flag Transitions

| Setter call | Tags removed before append | Tag appended |
|---|---|---|
| `.private(true)` | `"private"`, `"public"` | `["private"]` |
| `.private(false)` | `"private"`, `"public"` | `["public"]` |
| `.closed(true)` | `"closed"`, `"open"` | `["closed"]` |
| `.closed(false)` | `"closed"`, `"open"` | `["open"]` |
| `.restricted(v)` / `.hidden(v)` / `.livekit(v)` | Unchanged (deferred pending Croissant probe) | Unchanged |

## 3. `fava-simple-groups::List` (`crates/fava-simple-groups/src/list.rs`)

### Read Accessors

```rust
impl List {
    /// Public saved groups from the event's tags, one group per readable row.
    pub fn groups(&self) -> Vec<SimpleGroup>;

    /// Encrypted saved groups, or `None` when encrypted rows are unknown (undecrypted or
    /// non-array plaintext).
    pub fn private_groups(&self) -> Option<Vec<SimpleGroup>>;

    /// Public relay-browser entries from the event's `r` tags.
    pub fn relays(&self) -> Vec<RelayUrl>;

    /// Encrypted relay-browser entries, or `None` when encrypted rows are unknown.
    pub fn private_relays(&self) -> Option<Vec<RelayUrl>>;
}
```

### Canonical Row Matching & Emission

- Group row matcher: `row[0] == "group" && row[1] == group.id() && RelayUrl::parse(row[2]).ok().as_ref() == Some(relay)`.
- Relay row matcher: `row[0] == "r" && RelayUrl::parse(row[1]).ok().as_ref() == Some(relay)`.
- Emitted relay string on add: `canonical_relay(relay)` strips a redundant trailing slash only when `RelayUrl::parse(trimmed).ok().as_ref() == Some(relay)`.

## 4. `fava-simple-groups` Composition & Admin Decoding

### Composition Signatures (`crates/fava-simple-groups/src/composition.rs`)

```rust
pub fn simple_groups_admined_by(
    fava: &Fava,
    people: impl Values<PublicKey> + Clone,
    group_hosts: impl IntoIterator<Item = RelayUrl>,
) -> LiveQuery<(PublicKey, SimpleGroup)>;

pub fn simple_groups_membered_by(
    fava: &Fava,
    people: impl Values<PublicKey> + Clone,
    group_hosts: impl IntoIterator<Item = RelayUrl>,
) -> LiveQuery<(PublicKey, SimpleGroup)>;
```

Each host subscribes to `Filter::new().kinds(kind).pubkeys(people)` under `.only_on_relays([host])`, wrapped by `.intersect_by(people, |(person, _)| *person)` so `people` is bound first in the outer discovery context and unrelated `p` entries in multi-member roster events remain excluded.

### Admin Role Filtering (`crates/fava-simple-groups/src/reads.rs`)

- Input `["p", hex]` -> `SimpleGroupAdmin { pubkey, roles: vec![] }`
- Input `["p", hex, ""]` -> `SimpleGroupAdmin { pubkey, roles: vec![] }`
- Input `["p", hex, "", "moderator", ""]` -> `SimpleGroupAdmin { pubkey, roles: vec!["moderator"] }`
- Input `["p", hex, "admin", "moderator"]` -> `SimpleGroupAdmin { pubkey, roles: vec!["admin", "moderator"] }`
