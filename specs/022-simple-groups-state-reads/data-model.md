# Data Model: Per-Relay NIP-29 Group State Reads with Event Identity and Lifecycle Visibility

**Feature**: `022-simple-groups-state-reads`  
**Date**: 2026-12-06  
**Spec**: [spec.md](spec.md)

This model defines every entity owned or projected by this feature, its owning crate, fields, decoding rules, and state transitions.

---

## 1. Domain Entities (`fava-simple-groups`)

### `SimpleGroup` *(existing, read methods updated)*

- **Owner**: `fava-simple-groups`
- **Fields**:
  - `id: String` — non-empty group identifier, retained verbatim.
  - `relays: Vec<RelayUrl>` — non-empty list of selected relay URLs in supplied order (duplicates preserved).
- **State-Read Relationships**:
  - `metadata(&self, fava)` -> one `(RelayUrl, LatestQuery<SimpleGroupMetadata>)` per entry in `self.relays()` in supplied order.
  - `admins(&self, fava)` -> one `(RelayUrl, LatestQuery<SimpleGroupAdmins>)` per entry in `self.relays()` in supplied order.
  - `members(&self, fava)` -> one `(RelayUrl, LatestQuery<SimpleGroupMembers>)` per entry in `self.relays()` in supplied order.

### `SimpleGroupMetadata` *(updated)*

- **Owner**: `fava-simple-groups`
- **Kind**: `KIND_SIMPLE_GROUP_METADATA` (`39000`)
- **Derives**: `Clone, Debug, PartialEq, Eq, PartialOrd, Ord`, `#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`
- **Fields**:
  - `event_id: EventId` *(new)* — authorizing kind `39000` event identity (`event.id`).
  - `relay_pubkey: PublicKey` *(new)* — event signer (`event.pubkey`).
  - `id: String` — non-empty group identifier from the first readable `d` tag.
  - `name: Option<String>` — first readable `name` tag value.
  - `picture: Option<String>` — first readable `picture` tag value.
  - `banner: Option<String>` — first readable `banner` tag value.
  - `about: Option<String>` — first readable `about` tag value.
  - `private: bool` — presence of a `private` tag.
  - `restricted: bool` — presence of a `restricted` tag.
  - `hidden: bool` — presence of a `hidden` tag.
  - `closed: bool` — presence of a `closed` tag.
  - `livekit: bool` — presence of a `livekit` tag.
  - `supported_kinds: Option<Vec<u16>>` — parsed `u16` entries from the first `supported_kinds` tag (`None` if tag absent; malformed entries skipped).
  - `parent: Option<String>` — first readable `parent` tag value.
  - `children: Vec<String>` — ordered values from all readable `child` tags.
  - `tags: Vec<Tag>` — every original raw tag in original order (preserved for `SimpleGroup::edit_metadata`).
- **Decoding Rules (`SimpleGroupMetadata::from_event`)**:
  - Returns `None` if `event.kind != 39000`.
  - Returns `None` if no `d` tag with a non-empty value is present.
  - Skips malformed optional tag values without failing decoding; preserves all raw tags verbatim.
  - Performs no signature, id, or NIP-11 relay-pubkey checks (owned by `fava-events` / trust boundary).

### `SimpleGroupAdmin` *(existing, UniFFI derive added)*

- **Owner**: `fava-simple-groups`
- **Derives**: `Clone, Debug, PartialEq, Eq, PartialOrd, Ord`, `#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]`
- **Fields**:
  - `pubkey: PublicKey` — administrator public key parsed from the `p` tag's second element.
  - `roles: Vec<String>` — ordered non-empty role labels from `tag[2..]` with empty `""` cells stripped.

### `SimpleGroupAdmins` *(new)*

- **Owner**: `fava-simple-groups`
- **Kind**: `KIND_SIMPLE_GROUP_ADMINS` (`39001`)
- **Derives**: `Clone, Debug, PartialEq, Eq, PartialOrd, Ord`, `#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`
- **Fields**:
  - `event_id: EventId` — authorizing kind `39001` event identity (`event.id`).
  - `relay_pubkey: PublicKey` — event signer (`event.pubkey`).
  - `admins: Vec<SimpleGroupAdmin>` — ordered list of decoded administrators from valid `p` rows.
- **Decoding Rules (`SimpleGroupAdmins::from_event`)**:
  - Returns `None` if `event.kind != 39001`.
  - Returns `None` if no `d` tag with a non-empty value is present.
  - Iterates `p` tags in original event tag order: skips any `p` tag missing a value or containing an unparsable hex public key; for each valid `p` tag, collects `tag[2..]` filtering out `""` while preserving non-empty role order.
  - Returns `Some(SimpleGroupAdmins { event_id, relay_pubkey, admins: vec![] })` when a valid kind `39001` event has zero valid `p` rows (present empty state, distinct from `None`).
  - Does not deduplicate `p` rows or reject unknown tags.

### `SimpleGroupMembers` *(new)*

- **Owner**: `fava-simple-groups`
- **Kind**: `KIND_SIMPLE_GROUP_MEMBERS` (`39002`)
- **Derives**: `Clone, Debug, PartialEq, Eq, PartialOrd, Ord`, `#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`
- **Fields**:
  - `event_id: EventId` — authorizing kind `39002` event identity (`event.id`).
  - `relay_pubkey: PublicKey` — event signer (`event.pubkey`).
  - `members: Vec<PublicKey>` — ordered list of decoded member public keys from valid `p` rows.
- **Decoding Rules (`SimpleGroupMembers::from_event`)**:
  - Returns `None` if `event.kind != 39002`.
  - Returns `None` if no `d` tag with a non-empty value is present.
  - Iterates `p` tags in original event tag order: skips any `p` tag missing a value or containing an unparsable hex public key.
  - Returns `Some(SimpleGroupMembers { event_id, relay_pubkey, members: vec![] })` when a valid kind `39002` event has zero valid `p` rows (present empty state, distinct from `None`).
  - Does not deduplicate `p` rows or reject unknown tags.

---

## 2. Subscription & Relay Lifecycle Entities (Existing Owners, Projected to UniFFI)

### `LatestQuery<T>` and `LatestSubscription<T>` *(existing in `fava`)*

- **Owner**: `fava`
- **Behavior**:
  - Lazy description (`LatestQuery<T>`): opens zero relay connections, `REQ`s, or cache observations before `.start()`.
  - Selection rule per `(relay, group, state kind)`: retains at most one newest admitted mappable event ordered by `(created_at, id)`. Older arrivals do not displace a newer event. A newer event from any signer on the same relay completely replaces the prior snapshot without merging entries. Deleting the current winner falls back to the next-newest remaining admitted event, or transitions to `None` if none remain.
  - Started handle (`LatestSubscription<T>`): exposes `live() -> Live<Option<T>>`, `requests() -> Live<Arc<[RelayRequest]>>`, `backfill() -> Live<Backfill>`, `close()`, and `stop()`.

### `Backfill` and `RelayRequest` *(existing in `fava-subscriptions`, newly projected to UniFFI)*

- **Owner**: `fava-subscriptions`
- **Types**:
  - `Backfill` (`Pending`, `NoRelays`, `Complete`): initial relay-read completion when `close_on_eose` is configured.
  - `RelayRequest` (`relay: Relay`, `filters: Arc<[FilterSnapshot]>`, `progress: Live<ReqProgress>`): one active relay demand held by a subscription.

### `Relay`, `Connection`, `ReqState`, `ReqProgress`, `TransportError` *(existing in `fava-relay`, newly projected to UniFFI)*

- **Owner**: `fava-relay`
- **Types**:
  - `Connection` (`Disconnected`, `Connecting`, `Connected`, `Retrying`): live socket connection state via `Relay::connection()`.
  - `TransportError` (`description() -> String`): last connection failure via `Relay::connect_error()`.
  - `ReqState` (`Pending`, `Active`, `Closed(String)`): per-connection wire state of a `REQ`.
  - `ReqProgress` (`state: ReqState`, `eose: bool`): live wire progress via `RelayRequest::progress()`.

---

## 3. Observable Outcome Matrix (State Transitions)

Callers distinguish every NIP-29 state-read outcome by composing the optional snapshot (`live()`) with native subscription lifecycle (`backfill()`, `requests()` -> `progress()`, `relay.connection()`, `relay.connect_error()`):

### One-Shot Mode (`skip_cache().close_on_eose()`)

| Relay Outcome | `backfill()` | `requests()` / `req.progress()` / `relay.connection()` | `live()` Snapshot | Consumer Interpretation |
|---|---|---|---|---|
| Still waiting | `Pending` | `req` present; `Pending` or `Active { eose: false }`; `Connecting` or `Connected` | `None` (or arriving) | In flight |
| Populated event + `EOSE` | `Complete` | `req` released after EOSE (`progress` ends `{ Active, eose: true }`) | `Some(snapshot)` (non-empty) | Confirmed populated state with `event_id` and `relay_pubkey` |
| Empty state event (0 valid `p` tags) + `EOSE` | `Complete` | `req` released after EOSE | `Some(snapshot)` (`admins`/`members` empty) | Confirmed present empty state with `event_id` and `relay_pubkey` |
| No state event + `EOSE` | `Complete` | `req` released after EOSE | `None` | Confirmed absent state on relay |
| Relay sends `CLOSED <reason>` | `Pending` (never `Complete`) | `req` stays in `requests()`; `progress = { Closed(reason), eose: false }` | `None` | Refused — fail closed, inspect `reason` |
| Relay unreachable / connect failure | `Pending` (never `Complete`) | `req` stays in `requests()`; `progress = { Pending, eose: false }`; `connection = Retrying`; `connect_error = Some(err)` | `None` | Unreachable — fail closed, inspect `err` |

### Ongoing Live Mode (without `close_on_eose()`)

| Phase / Transition | `req.progress()` | `relay.connection()` / `connect_error()` | `live()` Snapshot | Consumer Interpretation |
|---|---|---|---|---|
| Initial catch-up before `EOSE` | `{ Pending \| Active, eose: false }` | `Connecting` -> `Connected` | `None` (or cached if `skip_cache` not set) | Catching up (not yet confirmed absent) |
| Initial `EOSE`, no event | `{ Active, eose: true }` | `Connected` | `None` | Confirmed absent on relay |
| Initial `EOSE`, empty state event | `{ Active, eose: true }` | `Connected` | `Some(snapshot)` (empty entries) | Available empty roster / admin list |
| Initial `EOSE` or live push, populated | `{ Active, eose: true }` | `Connected` | `Some(snapshot)` (populated) | Live current state |
| Live replacement clears all entries | `{ Active, eose: true }` | `Connected` | `Some(new_snapshot)` (new `event_id`, empty entries) | Live transition to available empty state |
| Current event deleted (no fallback left) | `{ Active, eose: true }` | `Connected` | `None` | Transitioned to absent |
| Relay disconnects and reconnects | Resets to `{ Pending, eose: false }` -> `{ Active, eose: false }` -> `{ Active, eose: true }` | `Connecting` / `Retrying` (with `connect_error` on failure) -> `Connected` | Prior `Some(snapshot)` retained | Disconnected / reconnecting; retained snapshot labeled last known |
| Relay sends `CLOSED <reason>` | `{ Closed(reason), eose: false }` | `Connected` | Prior `Some(snapshot)` retained (or `None`) | Refused with `reason`; retained snapshot labeled last known |

---

## 4. Swift / UniFFI Projection Mapping

| Rust Type (Owner) | UniFFI Kind | Swift Name & Shape | Live Wrapper (`LiveSource`) |
|---|---|---|---|
| `Connection` (`fava-relay`) | `uniffi::Enum` | `enum Connection { disconnected, connecting, connected, retrying }` | `LiveConnection` (`Connection`) |
| `ReqState` (`fava-relay`) | `uniffi::Enum` | `enum ReqState { pending, active, closed(String) }` | — |
| `ReqProgress` (`fava-relay`) | `uniffi::Record` | `struct ReqProgress { state: ReqState, eose: Bool }` | `LiveReqProgress` (`ReqProgress`) |
| `TransportError` (`fava-relay`) | `uniffi::Object` | `class TransportError { func description() -> String }` | `LiveConnectError` (`TransportError?`) |
| `Relay` (`fava-relay`) | `uniffi::Object` | `class Relay { url(), connection(), connectError() }` | — |
| `Backfill` (`fava-subscriptions`) | `uniffi::Enum` | `enum Backfill { pending, noRelays, complete }` | `LiveBackfill` (`Backfill`) |
| `RelayRequest` (`fava-subscriptions`) | `uniffi::Object` | `class RelayRequest { relay(), progress() }` | `LiveRelayRequests` (`[RelayRequest]`) |
| `SimpleGroupAdmin` (`fava-simple-groups`) | `uniffi::Record` | `struct SimpleGroupAdmin { pubkey: PublicKey, roles: [String] }` | — |
| `SimpleGroupMetadata` (`fava-simple-groups`) | `uniffi::Object` | `class SimpleGroupMetadata { eventId(), relayPubkey(), id(), ... }` | `LiveSimpleGroupMetadata` (`SimpleGroupMetadata?`) |
| `SimpleGroupAdmins` (`fava-simple-groups`) | `uniffi::Object` | `class SimpleGroupAdmins { eventId(), relayPubkey(), admins() }` | `LiveSimpleGroupAdmins` (`SimpleGroupAdmins?`) |
| `SimpleGroupMembers` (`fava-simple-groups`) | `uniffi::Object` | `class SimpleGroupMembers { eventId(), relayPubkey(), members() }` | `LiveSimpleGroupMembers` (`SimpleGroupMembers?`) |
| `(RelayUrl, LatestQuery<SimpleGroupMetadata>)` | `uniffi::Object` | `class SimpleGroupMetadataQuery` | — |
| `(RelayUrl, LatestSubscription<SimpleGroupMetadata>)` | `uniffi::Object` | `class SimpleGroupMetadataSubscription` | — |
| `(RelayUrl, LatestQuery<SimpleGroupAdmins>)` | `uniffi::Object` | `class SimpleGroupAdminsQuery` | — |
| `(RelayUrl, LatestSubscription<SimpleGroupAdmins>)` | `uniffi::Object` | `class SimpleGroupAdminsSubscription` | — |
| `(RelayUrl, LatestQuery<SimpleGroupMembers>)` | `uniffi::Object` | `class SimpleGroupMembersQuery` | — |
| `(RelayUrl, LatestSubscription<SimpleGroupMembers>)` | `uniffi::Object` | `class SimpleGroupMembersSubscription` | — |
