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

## Thread Reading (`fava-event-builder`)

One single public type (`ThreadTarget`) with zero duplicated fields, returned by two pure functions (`thread_root` and `thread_parent`) alongside `reply_filter`:

```rust
/// The thread root or direct reply parent parsed from an event's NIP-10 (`kind: 1`) or
/// NIP-22 (`kind: 1111`) tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThreadTarget {
    /// A Nostr event referenced by id (`e` / `E` tag).
    Event {
        id: EventId,
        /// The event's kind (`Some(KIND_TEXT_NOTE)` for NIP-10; parsed `u16` from the first
        /// readable `K` / `k` tag for NIP-22, `None` when absent or non-numeric).
        kind: Option<u16>,
        /// The event's author (NIP-10 `e` tag author slot; NIP-22 first readable `P`/`p` tag,
        /// falling back to the `E`/`e` tag's author slot).
        author: Option<PublicKey>,
        /// Relay hint carried by the tag, `None` when absent or empty.
        hint: Option<String>,
    },
    /// A replaceable or addressable event referenced by coordinate (`a` / `A` tag),
    /// optionally paired with a specific version id (`e` / `E` tag).
    ///
    /// Its kind and author are `coordinate.kind` and `coordinate.public_key`.
    Coordinate {
        coordinate: Coordinate,
        /// Specific event id paired with the coordinate (`e` / `E` tag), when present.
        id: Option<EventId>,
        /// Relay hint carried by the `a`/`A` tag (or paired `e`/`E` tag), `None` when absent or empty.
        hint: Option<String>,
    },
    /// An external identifier referenced by a NIP-22 `I` / `i` tag (NIP-73).
    External {
        id: String,
        /// External resource type from the first readable `K` / `k` tag (for example `"web"`).
        kind: Option<String>,
        /// Source hint carried by the `i`/`I` tag, `None` when absent or empty.
        hint: Option<String>,
    },
}

impl ThreadTarget {
    /// The author public key, when known (`author` for `Event`, `Some(coordinate.public_key)`
    /// for `Coordinate`, `None` for `External`).
    pub fn author(&self) -> Option<PublicKey>;

    /// The relay or source hint carried by the target tag, when present and non-empty.
    pub fn hint(&self) -> Option<&str>;

    /// The Nostr event id, when known (`Event { id, .. }` or `Coordinate { id: Some(id), .. }`).
    pub fn event_id(&self) -> Option<EventId>;

    /// The coordinate, when this target is a [`Self::Coordinate`].
    pub fn coordinate(&self) -> Option<&Coordinate>;
}

/// The root of the thread `event` belongs to, parsed from NIP-10 `e` tags (`kind: 1`) or
/// NIP-22 uppercase root tags (`kind: 1111`), or `None` when `event` names no thread root.
pub fn thread_root(event: &Event) -> Option<ThreadTarget>;

/// The direct parent `event` replies to, parsed from NIP-10 `e` tags (`kind: 1`) or
/// NIP-22 lowercase parent tags (`kind: 1111`), or `None` when `event` names no parent.
pub fn thread_parent(event: &Event) -> Option<ThreadTarget>;
```

### Parsing Rules Matrix

| Event Kind | `thread_root(event)` | `thread_parent(event)` |
|---|---|---|
| `1` (`KIND_TEXT_NOTE`) | NIP-10: first `e` marked `"root"`, else first `e` marked `"reply"`, else first `e` not marked `"mention"`. `None` if no valid `EventId` `e` tag exists. Author from 5th slot (marked) or 4th slot (positional); `hint` from non-empty 3rd slot; `kind: Some(KIND_TEXT_NOTE)`. | NIP-10: first `e` marked `"reply"`, else first `e` marked `"root"`, else last `e` not marked `"mention"`. `None` if no valid `EventId` `e` tag exists. Author from 5th slot (marked) or 4th slot (positional); `hint` from non-empty 3rd slot; `kind: Some(KIND_TEXT_NOTE)`. |
| `1111` (`KIND_COMMENT`) | NIP-22 uppercase scope: first readable root identity family wins (`I` alone -> `External`, or `A` + optional first `E` / `E` + optional first `A` -> `Coordinate` when `A` is present else `Event`); first readable `K` (parsed as `u16` for `Event`, kept as `String` for `External`); `author` for `Event` from first readable `P` falling back to `E`'s 4th-slot author; `hint` from non-empty 3rd slot (`A` preferred over paired `E`). `None` if no readable `A`, `E`, or `I` tag exists. | NIP-22 lowercase scope: identical single-family rules over `a`, `e`, `i`, `k`, `p`. `None` if no readable `a`, `e`, or `i` tag exists. |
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
```

Copies every `Some(...)` field (`ids`, `authors`, `kinds`, `since`, `until`, `limit`) and every `(letter, values)` entry in `generic_tags` into static `Filter` slots, preserving empty `Some(BTreeSet::new())` sets exactly. (`From<FilterSnapshot> for Vec<Filter>` is prohibited by Rust's orphan rule E0117, and `fava.md` A30 keeps `subscribe`/`query` on `impl Into<Vec<Filter>>`; callers pass `Filter::from(reply_filter(&target))`.)
