# Rust Public API Contract: `fava-simple-groups` State Reads & `fava-repl` Bindings

**Feature**: `022-simple-groups-state-reads`  
**Date**: 2026-12-06  
**Spec**: [spec.md](../spec.md)

---

## 1. `fava-simple-groups` Public Exports (`crates/fava-simple-groups/src/lib.rs`)

### Re-exported Types

```rust
pub use composition::{SimpleGroupQueries, simple_groups_admined_by, simple_groups_membered_by};
pub use list::List;
pub use metadata::{SimpleGroupMetadata, SimpleGroupMetadataEdit};
pub use reads::{SimpleGroupAdmin, SimpleGroupAdmins, SimpleGroupMembers, simple_groups_on};
```

### Snapshot Structs & Pure Decoders

```rust
/// A simple group's display metadata and every original row, including unknown rows.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupMetadata {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub id: String,
    pub name: Option<String>,
    pub picture: Option<String>,
    pub banner: Option<String>,
    pub about: Option<String>,
    pub private: bool,
    pub restricted: bool,
    pub hidden: bool,
    pub closed: bool,
    pub livekit: bool,
    pub supported_kinds: Option<Vec<u16>>,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub tags: Vec<Tag>,
}

impl SimpleGroupMetadata {
    /// Decodes kind-39000 metadata with a nonempty `d` tag. Unreadable optional values are
    /// skipped; every original row is retained in `tags`.
    pub fn from_event(event: &Event) -> Option<Self>;
}

/// An administrator and their relay-defined role labels.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]
pub struct SimpleGroupAdmin {
    pub pubkey: PublicKey,
    pub roles: Vec<String>,
}

/// A simple group's administrator roster from one kind-39001 state event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupAdmins {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub admins: Vec<SimpleGroupAdmin>,
}

impl SimpleGroupAdmins {
    /// Decodes a kind-39001 administrator event with a nonempty `d` tag.
    /// Malformed `p` rows are skipped and empty `""` role cells are stripped while preserving
    /// non-empty role order. A valid event with zero valid `p` rows decodes as `Some` with an
    /// empty `admins` list.
    pub fn from_event(event: &Event) -> Option<Self>;
}

/// A simple group's member roster from one kind-39002 state event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]
pub struct SimpleGroupMembers {
    pub event_id: EventId,
    pub relay_pubkey: PublicKey,
    pub members: Vec<PublicKey>,
}

impl SimpleGroupMembers {
    /// Decodes a kind-39002 member event with a nonempty `d` tag.
    /// Malformed `p` rows are skipped. A valid event with zero valid `p` rows decodes as `Some`
    /// with an empty `members` list.
    pub fn from_event(event: &Event) -> Option<Self>;
}
```

### Per-Relay State Read Methods on `SimpleGroup`

```rust
impl SimpleGroup {
    /// Per-relay lazy metadata reads (`kind: 39000`, `#d: [self.id()]`) in the handle's supplied
    /// relay order. Each query asks and admits only its paired relay without consulting routers
    /// or checking NIP-11 relay keys, and tracks the single newest matching event by
    /// `(created_at, id)`. Nothing starts until [`LatestQuery::start`].
    pub fn metadata(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)>;

    /// Per-relay lazy administrator reads (`kind: 39001`, `#d: [self.id()]`) in the handle's
    /// supplied relay order. Same relay-isolation, laziness, and newest-event semantics as
    /// [`metadata`](Self::metadata).
    pub fn admins(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)>;

    /// Per-relay lazy member reads (`kind: 39002`, `#d: [self.id()]`) in the handle's supplied
    /// relay order. Same relay-isolation, laziness, and newest-event semantics as
    /// [`metadata`](Self::metadata).
    pub fn members(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)>;
}
```

### Removed Signatures (Clean Break — FR-002)

- Removed: `SimpleGroup::metadata(&self, fava: &Fava) -> LatestQuery<SimpleGroupMetadata>` (group-wide metadata read).
- Removed: `SimpleGroup::admins(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, SimpleGroupAdmin)>)>` (flattened item-set admin read).
- Removed: `SimpleGroup::members(&self, fava: &Fava) -> Vec<(RelayUrl, LiveQuery<(PublicKey, PublicKey)>)>` (flattened item-set member read).
- Zero compatibility aliases or wrappers are retained.

### Preserved Compatible Operations (FR-012)

- `SimpleGroup::edit_metadata(&self, current: Option<&SimpleGroupMetadata>) -> SimpleGroupMetadataEdit` — unchanged signature and tag-preservation behavior.
- `simple_groups_on(fava: &Fava, relay: RelayUrl) -> LiveQuery<(PublicKey, SimpleGroupMetadata)>` — unchanged signature; each decoded `SimpleGroupMetadata` now carries `event_id` and `relay_pubkey`.
- `simple_groups_admined_by`, `simple_groups_membered_by`, `simple_groups_saved_by`, `SimpleGroupQueries::with_metadata`, `SimpleGroupQueries::content_subscriptions` — unchanged signatures and behavior.

---

## 2. Canonical Consumer Usage Patterns

### One-Shot Fresh, Fail-Closed Read (e.g., TTS29 Daemon)

```rust
let group = SimpleGroup::new("tts", ["wss://groups.example"])?;
let (_, admins_query) = group.admins(&fava).into_iter().next().unwrap();
let sub = admins_query.skip_cache().close_on_eose().start();

let req = sub.requests().snapshot()[0].clone();
let mut backfill = sub.backfill();
let mut progress = req.progress.clone();
let mut connect_error = req.relay.connect_error();

// Wait reactively for completion, refusal, or connection error (no polling):
// - Backfill::Complete + sub.live().snapshot() == Some(snap) -> present (populated or empty), snap.event_id & snap.relay_pubkey
// - Backfill::Complete + sub.live().snapshot() == None       -> confirmed absent on relay
// - ReqState::Closed(reason)                                 -> relay refused; fail closed
// - connect_error.snapshot().is_some()                       -> relay unreachable; fail closed
sub.stop();
```

### Ongoing Live Read with Availability & Last-Known Separation (e.g., `infra-monitor`)

```rust
let group = SimpleGroup::new("ops", ["wss://groups.example"])?;
let (_, members_query) = group.members(&fava).into_iter().next().unwrap();
let sub = members_query.start();

let members = sub.live();                          // Live<Option<SimpleGroupMembers>>
let req = sub.requests().snapshot()[0].clone();
let progress = req.progress;                       // Live<ReqProgress> (state + eose; resets on reconnect)
let connection = req.relay.connection();           // Live<Connection>
let connect_error = req.relay.connect_error();     // Live<Option<TransportError>>
```

---

## 3. `fava-repl` Module Contract (`examples/fava-repl/modules/fava_simple_groups/`)

### `SimpleGroup` Methods in REPL

All three state reads return a list of `{ relay: String, query: LatestQuery }` records, one per relay on the handle in supplied order:

- `$group.metadata($fava)` -> `[{ relay, query: LatestQuery<SimpleGroupMetadata> }, ...]`
- `$group.admins($fava)` -> `[{ relay, query: LatestQuery<SimpleGroupAdmins> }, ...]`
- `$group.members($fava)` -> `[{ relay, query: LatestQuery<SimpleGroupMembers> }, ...]`

Each `query` supports every existing REPL `LatestQuery` method (`skip_cache()`, `close_on_eose()`, `with_session(...)`, `use_relays(...)`, `start()`), and `.start()` returns `StartedLatest` (`live`, `requests()`, `backfill()`, `close()`, `stop()`).

### Snapshot Decoders & JSON Rendering in REPL

- `SimpleGroupMetadata::from_event($event)` -> `SimpleGroupMetadata | null`; rendered JSON includes `"event_id"` and `"relay_pubkey"` alongside `"id"`, `"name"`, `"picture"`, `"banner"`, `"about"`, flags, `"supported_kinds"`, `"parent"`, `"children"`, and `"tags"`.
- `SimpleGroupAdmins::from_event($event)` -> `{ event_id, relay_pubkey, admins: [{ pubkey, roles }] } | null`.
- `SimpleGroupMembers::from_event($event)` -> `{ event_id, relay_pubkey, members: [PublicKey, ...] } | null`.
