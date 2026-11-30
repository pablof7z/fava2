# Data Model: `012-event-builder-repost-and-threads`

All new public types live in `fava-event-builder` (`crates/fava-event-builder/src/lib.rs`) and kind constants in `fava-primitives` (`crates/fava-primitives/src/kind.rs`).

## Kind Constants (`fava-primitives`)

| Constant | Value | Meaning |
|---|---|---|
| `KIND_REPOST` | `6` | NIP-18 repost of a `kind: 1` text note |
| `KIND_GENERIC_REPOST` | `16` | NIP-18 generic repost of any non-`kind: 1` event |

Re-exported at the root of `fava-primitives` alongside `KIND_TEXT_NOTE` and `KIND_COMMENT`.

## Repost Construction (`fava-event-builder`)

```rust
impl EventBuilder {
    /// A NIP-18 repost of `target`: kind 6 (`KIND_REPOST`) for a kind 1 text note, or kind 16
    /// (`KIND_GENERIC_REPOST`) for any other kind.
    pub fn repost(target: &Event) -> Self;
}
```

### Repost Field Matrix

| Target Event | Draft `kind` | Draft `tags` (in order) | Draft `content` |
|---|---|---|---|
| Signed `kind: 1` (not protected) | `6` | `["e", id, "", author]`, `["p", author]` | `serde_json::to_string(target)` |
| Signed regular non-`1` (e.g., `1063`, `1111`, `6`, `16`) | `16` | `["e", id, "", author]`, `["p", author]`, `["k", "<kind>"]` | `serde_json::to_string(target)` |
| Signed replaceable (`0`, `3`, `10000..=19999`) | `16` | `["a", "<kind>:<author>:"]`, `["e", id, "", author]`, `["p", author]`, `["k", "<kind>"]` | `serde_json::to_string(target)` |
| Signed addressable (`30000..=39999`) | `16` | `["a", "<kind>:<author>:<d>"]`, `["e", id, "", author]`, `["p", author]`, `["k", "<kind>"]` | `serde_json::to_string(target)` |
| Any target with `["-"]` (NIP-70) or `sig == None` | Same as above | Same as above | `""` |

### UniFFI Projection (`crates/fava-event-builder/src/uniffi.rs`)

```rust
#[fava_uniffi::export]
impl EventBuilder {
    /// A NIP-18 repost of `target`: kind 6 for a kind 1 note, kind 16 otherwise.
    #[uniffi::constructor(name = "repost")]
    fn uniffi_repost(target: &Arc<Event>) -> Arc<Self> {
        Arc::new(Self::repost(target))
    }
}
```

## Thread Reading Types (`fava-event-builder`)

```rust
/// The target a thread root or direct parent names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadReference {
    /// A Nostr event referenced by id (`e` / `E` tag).
    Event {
        id: EventId,
        /// The relay hint carried by the tag, `None` when absent or empty.
        hint: Option<String>,
        /// The author public key carried by the tag, when present and valid hex.
        author: Option<PublicKey>,
    },
    /// A replaceable or addressable event referenced by coordinate (`a` / `A` tag),
    /// optionally paired with a specific event id (`e` / `E` tag).
    Coordinate {
        coordinate: Coordinate,
        id: Option<EventId>,
        /// The relay hint carried by the coordinate (or paired event) tag, when non-empty.
        hint: Option<String>,
        /// The author public key from the paired event tag or coordinate.
        author: Option<PublicKey>,
    },
    /// An external identifier referenced by a NIP-22 `I` / `i` tag (NIP-73).
    External {
        id: String,
    },
}

/// The root of the thread an event belongs to, read from NIP-10 `e` tags (kind 1) or
/// NIP-22 uppercase root tags (`A`, `E`, `I`, `K`, `P` on kind 1111).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadRoot {
    pub target: ThreadReference,
    /// The root kind (`"1"` for NIP-10; first readable `K` tag for NIP-22).
    pub kind: Option<String>,
    /// The root author (from NIP-10 root `e` tag author slot, or first readable `P` tag / `E` author in NIP-22).
    pub author: Option<PublicKey>,
}

/// The direct parent an event replies to, read from NIP-10 `e` tags (kind 1) or
/// NIP-22 lowercase parent tags (`a`, `e`, `i`, `k`, `p` on kind 1111).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadParent {
    pub target: ThreadReference,
    /// The parent kind (`"1"` for NIP-10; first readable `k` tag for NIP-22).
    pub kind: Option<String>,
    /// The parent author (from NIP-10 parent `e` tag author slot, or first readable `p` tag / `e` author in NIP-22).
    pub author: Option<PublicKey>,
}
```

### Parsing Rules Matrix

| Event Kind | `ThreadRoot::of(event)` | `ThreadParent::of(event)` |
|---|---|---|
| `1` (`KIND_TEXT_NOTE`) | NIP-10: first `e` marked `"root"`, else first `e` marked `"reply"`, else first `e` not marked `"mention"`. `None` if no valid `EventId` `e` tag exists. Author from 5th slot (marked) or 4th slot (positional). `kind: Some("1")`. | NIP-10: first `e` marked `"reply"`, else first `e` marked `"root"`, else last `e` not marked `"mention"`. `None` if no valid `EventId` `e` tag exists. `kind: Some("1")`. |
| `1111` (`KIND_COMMENT`) | NIP-22 uppercase scope: first readable root identity family wins (`I` alone, or `A` + optional first `E`, or `E` + optional first `A`), first readable `K`, first readable `P` (falling back to `E`'s 4th-slot author or `A`'s `coordinate.public_key`). `None` if no readable `A`, `E`, or `I` tag exists. | NIP-22 lowercase scope: first readable parent identity family wins (`i` alone, or `a` + optional first `e`, or `e` + optional first `a`), first readable `k`, first readable `p` (falling back to `e`'s 4th-slot author or `a`'s `coordinate.public_key`). `None` if no readable `a`, `e`, or `i` tag exists. |
| Any other kind | `None` | `None` |

## Reply-Thread Filter Helper (`fava-event-builder` + `fava`)

```rust
/// A filter matching replies to `target`: NIP-10 kind 1 replies for a text note,
/// or NIP-22 kind 1111 comments otherwise.
pub fn reply_filter(target: &Event) -> FilterSnapshot;
```

| Target Event | Returned `FilterSnapshot` |
|---|---|
| `target.kind == 1` | `FilterSnapshot::new().kind(KIND_TEXT_NOTE).event(target.id)` (`kinds: [1], #e: [target.id]`) |
| `target.coordinate().is_some()` | `FilterSnapshot::new().kind(KIND_COMMENT).custom_tag(SingleLetterTag::UPPERCASE_A, coordinate.to_string())` (`kinds: [1111], #A: [coordinate]`) |
| `target.kind == 1111` | `FilterSnapshot::new().kind(KIND_COMMENT).event(target.id)` (`kinds: [1111], #e: [target.id]`) |
| Any other regular/ephemeral kind | `FilterSnapshot::new().kind(KIND_COMMENT).custom_tag(SingleLetterTag::UPPERCASE_E, target.id.to_hex())` (`kinds: [1111], #E: [target.id]`) |

### `FilterSnapshot` -> `fava::Filter` Conversion (`crates/fava/src/filter.rs`)

```rust
impl From<FilterSnapshot> for Filter { ... }
impl From<FilterSnapshot> for Vec<Filter> {
    fn from(snapshot: FilterSnapshot) -> Self {
        vec![Filter::from(snapshot)]
    }
}
```

Copies every `Some(...)` field (`ids`, `authors`, `kinds`, `since`, `until`, `limit`) and every `(letter, values)` entry in `generic_tags` into static `Filter` slots, preserving empty `Some(BTreeSet::new())` sets exactly.
