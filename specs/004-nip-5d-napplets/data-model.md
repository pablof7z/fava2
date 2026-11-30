# Data Model: `fava-napplets`

All public types live in `crates/fava-napplets`. Every value type derives `Clone, Debug, PartialEq, Eq, PartialOrd, Ord` (and `Hash` where supported by all fields, noting `Tag` derives `Hash`) so manifests compose natively with `fava::LiveQuery` (`BTreeSet<V>`) and `fava::SortedQuery`.

## Kind Constants

| Constant | Value | Meaning |
|---|---|---|
| `KIND_NAPPLET_SNAPSHOT` | `5129` | Regular pinned snapshot manifest (no `d` tag) |
| `KIND_NAPPLET_ROOT` | `15129` | Replaceable author root manifest (no `d` tag) |
| `KIND_NAPPLET_NAMED` | `35129` | Addressable named manifest (requires non-empty `d` tag) |

## Types

### `NappletKind`

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NappletKind {
    Snapshot,
    Root,
    Named,
}
```

- `as_u16(self) -> u16`: returns `5129`, `15129`, or `35129`.
- `TryFrom<u16>` (error `ParseError`): maps `5129` / `15129` / `35129`, rejects any other kind.

### `NappletRef`

Typed reference to a single NIP-5D manifest (no Bech32 strings; no embedded relay list).

```rust
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NappletRef {
    Snapshot(EventId),
    Root(PublicKey),
    Named {
        author: PublicKey,
        identifier: String,
    },
}
```

- `NappletRef::snapshot(id: EventId) -> Self`
- `NappletRef::root(author: PublicKey) -> Self`
- `NappletRef::named(author: PublicKey, identifier: impl Into<String>) -> Result<Self, ParseError>` — rejects empty `identifier`.
- `TryFrom<Coordinate>` (error `ParseError`):
  - `kind == 15129 && identifier.is_empty()` -> `NappletRef::Root(public_key)`
  - `kind == 35129 && !identifier.is_empty()` -> `NappletRef::Named { author: public_key, identifier }`
  - Otherwise -> `Err(ParseError)`
- `NappletRef::kind(&self) -> NappletKind`
- `NappletRef::filter(&self) -> Filter`:
  - `Snapshot(id)` -> `Filter::new().kinds(KIND_NAPPLET_SNAPSHOT).ids(*id)`
  - `Root(author)` -> `Filter::new().kinds(KIND_NAPPLET_ROOT).authors(*author)`
  - `Named { author, identifier }` -> `Filter::new().kinds(KIND_NAPPLET_NAMED).authors(*author).identifier(identifier.clone())`

### `NappletManifest`

```rust
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletManifest {
    pub id: EventId,
    pub pubkey: PublicKey,
    pub created_at: Timestamp,
    pub kind: NappletKind,
    pub identifier: Option<String>,
    pub artifact_hash: String,
    pub title: Option<String>,
    pub description: String,
    pub required_capabilities: Vec<String>,
    pub optional_capabilities: Vec<String>,
    pub archetypes: Vec<String>,
    pub intents: Vec<NappletIntent>,
    pub servers: Vec<String>,
    pub icon: Option<NappletIcon>,
    pub screenshots: Vec<NappletMedia>,
    pub preview: Option<NappletMedia>,
    pub source: Option<String>,
    pub source_commit: Option<String>,
    pub source_archive: Option<NappletSourceArchive>,
    pub parent: Option<Coordinate>,
    pub root: Option<Coordinate>,
    pub tags: Vec<Tag>,
}
```

Methods:
- `from_event(event: &Event) -> Result<Self, ParseError>`
- `d_tag(&self) -> &str` — `self.identifier.as_deref().unwrap_or("")` (for NIP-5D's `(dTag, artifactHash)` identity tuple).
- `reference(&self) -> NappletRef` — returns `Snapshot(id)`, `Root(pubkey)`, or `Named { author: pubkey, identifier }`.
- `coordinate(&self) -> Option<Coordinate>` — returns `Some(Coordinate)` for `Root` / `Named`, `None` for `Snapshot`.
- `missing_capabilities<S: AsRef<str>>(&self, available: impl IntoIterator<Item = S>) -> Vec<&str>` — returns declared `required_capabilities` absent from `available`, preserving manifest order.
- `is_supported_by<S: AsRef<str>>(&self, available: impl IntoIterator<Item = S>) -> bool` — `self.missing_capabilities(available).is_empty()`.

### Supporting Value Types

```rust
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletIntent {
    pub identity: String,
    pub params: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletIcon {
    pub sha256: String,
    pub mime_type: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletDimensions {
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletMedia {
    pub sha256: String,
    pub mime_type: Option<String>,
    pub dimensions: Option<NappletDimensions>,
    pub size: Option<u64>,
    pub duration: Option<std::time::Duration>,
    pub alt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NappletSourceArchive {
    pub url: String,
    pub sha256: String,
    pub mime_type: String,
}
```

## Field Parsing & Ignore Rules Matrix

| Field / Tag | Hard Reject? | Parsing & Ignore Rule |
|---|---|---|
| `event.kind` | **Yes** | Must be `5129`, `15129`, or `35129`. |
| `x` | **Yes** | Must appear **exactly once**; value (`tag.content()`) must be 64-char lowercase ASCII hex (`[0-9a-f]{64}`). |
| `d` | **Yes** | On `35129`: must appear **exactly once** with non-empty value. On `5129` and `15129`: must appear **0 times**. |
| `content` | No | Stored verbatim as plain-text `description`. |
| `title` | No | First `title` tag with non-empty value (`tag.content()`). |
| `R` | No | Every `R` tag with non-empty `tag.content()`, deduplicated in first-seen order. No domain allowlist. |
| `O` | No | Every `O` tag with non-empty `tag.content()`, deduplicated in first-seen order. No domain allowlist. |
| `z` | No | Every `z` tag with non-empty `tag.content()`, deduplicated in first-seen order. No archetype allowlist. |
| `i` | No | `tag[1]` must be non-empty, contain no `?`, and contain no ASCII whitespace; each `tag[2..]` parameter must be non-empty with no ASCII whitespace. Malformed `i` tags are skipped. |
| `server` | No | Every `server` tag with non-empty `tag.content()`, deduplicated in first-seen order. |
| `icon` | No | Must appear once with `tag.len() == 3`, `tag[1]` = 64-char lowercase hex, `tag[2]` in `{"image/png", "image/jpeg", "image/webp"}`. Otherwise `None`. |
| `screenshot` | No | NIP-92 `key value` fields (`tag[1..]`, split at first `' '`). Requires exactly one valid lowercase-hex `x` field; otherwise entry is skipped. Optional fields (`m`, `dim`, `size`, `alt`): repeated or malformed optional field is dropped while entry survives; a syntactically valid `m` must be `image/png`, `image/jpeg`, or `image/webp` (case-insensitive) or the entry is skipped (cannot match decoded screenshot format per NIP-5D). `duration` ignored on screenshots. Order of usable screenshots preserved. |
| `preview` | No | Same NIP-92 parsing as `screenshot`, plus optional `duration` (non-negative finite decimal seconds -> `std::time::Duration`). A syntactically valid `m` must be `video/*` (case-insensitive) or the entry is skipped; malformed or repeated `m` drops only `m`. If >1 `preview` tag exists, `preview` is `None`. |
| `source` | No | Must appear once with `tag.len() == 2`, no whitespace, not Windows drive path (`C:\...`), not `file:`. Valid if absolute URL with scheme `http`, `https`, `ssh`, `git`, or `nostr` (`nostr://<non-empty>`), OR Git scp-like `[user@]host:path` without `://`. Otherwise `None`. |
| `source-commit` | No | Must appear once with `tag.len() == 2`, 40-char or 64-char lowercase hex, AND `source` must be `Some(...)`. Otherwise `None`. |
| `source-archive` | No | Must appear once with `tag.len() == 4`, `tag[1]` absolute `https://` URL with no username, password, or `#` fragment, `tag[2]` 64-char lowercase hex, `tag[3]` valid `type/subtype` MIME string. Otherwise `None`. |
| `a` / `A` | No | Only parsed on `5129`. Each must appear at most once; `tag.content()` parsed via `Coordinate::from_str` (tolerating an optional NIP-01 relay hint in `tag[2]`) and must be a valid napplet address (`35129` with non-empty `d`, or `15129` with empty `d`). Otherwise `None`. |
| `tags` | No | All original `event.tags` cloned in order, including unknown tags. |
