# Contract: `fava-relay-nip29` Crate API, Wire Schema & Error Contract

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [../spec.md](../spec.md)

Defines the public Rust API, NIP-29 kinds/tags, `RelayPolicy` behaviors, and error prefixes for the new Rust-only `fava-relay-nip29` crate (`crates/fava-relay-nip29/`, zero client dependencies in `[dependencies]`, zero `rusqlite`, zero `uniffi`).

---

## 1. Event Kind Constants

```rust
pub const KIND_GROUP_PUT_USER: u16 = 9000;
pub const KIND_GROUP_REMOVE_USER: u16 = 9001;
pub const KIND_GROUP_EDIT_METADATA: u16 = 9002;
pub const KIND_GROUP_DELETE_EVENT: u16 = 9005;
pub const KIND_GROUP_CREATE_GROUP: u16 = 9007;
pub const KIND_GROUP_DELETE_GROUP: u16 = 9008;
pub const KIND_GROUP_CREATE_INVITE: u16 = 9009;
pub const KIND_GROUP_UPDATE_PIN_LIST: u16 = 9010;
pub const KIND_GROUP_JOIN_REQUEST: u16 = 9021;
pub const KIND_GROUP_LEAVE_REQUEST: u16 = 9022;

pub const KIND_GROUP_METADATA: u16 = 39000;
pub const KIND_GROUP_ADMINS: u16 = 39001;
pub const KIND_GROUP_MEMBERS: u16 = 39002;
pub const KIND_GROUP_ROLES: u16 = 39003;
pub const KIND_GROUP_PARTICIPANTS: u16 = 39004;
pub const KIND_GROUP_PINS: u16 = 39005;
```

---

## 2. Public Types & Builder API

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nip29Error {
    Storage(fava_event_store::CacheError),
    InvalidConfig(String),
}
// Manual `std::fmt::Display`, `std::error::Error`, and `From<CacheError>` (no `thiserror`).

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RoleDefinition {
    pub name: String,
    pub description: Option<String>,
}

impl RoleDefinition {
    pub fn new(name: impl Into<String>, description: Option<impl Into<String>>) -> Self;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GroupMetadata {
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
    pub extra_tags: Vec<Tag>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PinTarget {
    Event(EventId),
    Coordinate(Coordinate),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupSnapshot {
    pub id: String,
    pub metadata: GroupMetadata,
    pub roles: Vec<RoleDefinition>,
    pub members: BTreeMap<PublicKey, Vec<String>>,
    pub pins: Vec<PinTarget>,
    pub active_invites: BTreeSet<String>,
}

impl GroupSnapshot {
    pub fn is_member(&self, pubkey: &PublicKey) -> bool;
    pub fn member_roles(&self, pubkey: &PublicKey) -> Option<&[String]>;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviousTagPolicy {
    #[default]
    Ignore,
    VerifyKnown,
    Require,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutUserTarget {
    pub pubkey: PublicKey,
    pub roles: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nip29Action {
    PutUser { group_id: String, targets: Vec<PutUserTarget> },
    RemoveUser { group_id: String, pubkeys: Vec<PublicKey> },
    EditMetadata { group_id: String, metadata: GroupMetadata },
    DeleteEvent { group_id: String, event_ids: Vec<EventId> },
    CreateGroup { group_id: String },
    DeleteGroup { group_id: String },
    CreateInvite { group_id: String, code: String, expires_at: Option<Timestamp> },
    UpdatePinList { group_id: String, pins: Vec<PinTarget> },
    JoinRequest { group_id: String, code: Option<String> },
    LeaveRequest { group_id: String },
}

impl Nip29Action {
    pub fn group_id(&self) -> &str;
    pub fn kind(&self) -> u16;
}

pub struct ActionContext<'a> {
    pub group: Option<&'a GroupSnapshot>,
    pub actor: PublicKey,
    pub actor_roles: &'a [String],
    pub actor_is_member: bool,
    pub action: &'a Nip29Action,
    pub event: &'a Event,
    pub connection: &'a ConnectionContext,
}

impl ActionContext<'_> {
    pub fn has_role(&self, role: &str) -> bool;
    pub fn is_member(&self) -> bool;
}

pub trait ActionAuthorizer: Send + Sync + 'static {
    fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision;
}

impl<F> ActionAuthorizer for F
where
    F: Fn(&ActionContext<'_>) -> WriteDecision + Send + Sync + 'static,
{
    fn allow_action(&self, ctx: &ActionContext<'_>) -> WriteDecision {
        (self)(ctx)
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultAuthorizer;
```

### `Nip29RelayBuilder` & `Nip29Relay`

```rust
#[derive(Clone)]
pub struct Nip29Relay { /* Arc<Nip29RelayInner> */ }

pub struct Nip29RelayBuilder { /* ... */ }

impl Nip29Relay {
    pub fn builder(store: Arc<dyn EventCache>, signer: Arc<dyn Signer>) -> Nip29RelayBuilder;

    pub fn relay_pubkey(&self) -> PublicKey;
    pub fn group(&self, group_id: &str) -> Option<GroupSnapshot>;
    pub fn groups(&self) -> Vec<GroupSnapshot>;
    pub fn is_member(&self, group_id: &str, pubkey: &PublicKey) -> bool;
    pub fn member_roles(&self, group_id: &str, pubkey: &PublicKey) -> Option<Vec<String>>;
}

// Wired into `fava-relay-server` via `RelayServerBuilder::policy(...)` (using
// `builder.store()` to share the `EventCache` with stateful policies):
//
// let server = RelayServer::builder(store);
// let nip29 = Nip29Relay::builder(server.store(), signer).build()?;
// let server = server.policy(nip29).info(...).auth(...).build();

impl Nip29RelayBuilder {
    /// Defaults to `[RoleDefinition::new("admin", Some("Group administrator")), RoleDefinition::new("moderator", Some("Group moderator"))]`.
    #[must_use]
    pub fn default_roles(self, roles: impl IntoIterator<Item = RoleDefinition>) -> Self;

    /// Roles granted to the group creator on `9007`. Defaults to `["admin"]`.
    #[must_use]
    pub fn creator_roles(self, roles: impl IntoIterator<Item = impl Into<String>>) -> Self;

    /// Installs a custom [`ActionAuthorizer`]. Defaults to [`DefaultAuthorizer`].
    #[must_use]
    pub fn authorizer(self, authorizer: impl ActionAuthorizer) -> Self;

    /// Installs a closure predicate as the [`ActionAuthorizer`] (`false` rejects with `"restricted: action not allowed"`).
    #[must_use]
    pub fn allow_action<F>(self, predicate: F) -> Self
    where
        F: Fn(&ActionContext<'_>) -> bool + Send + Sync + 'static;

    /// Sets `previous` tag verification policy (default: [`PreviousTagPolicy::Ignore`]).
    #[must_use]
    pub fn previous_tag_policy(self, policy: PreviousTagPolicy) -> Self;

    /// Whether `9008` (`delete-group`) also hard-deletes all `#h` events of public/non-hidden groups
    /// (default: `false`; `private` and `hidden` groups always delete their `#h` events except the `9008` trigger itself).
    #[must_use]
    pub fn delete_group_events_on_delete(self, delete: bool) -> Self;

    /// Controls whether events without an `h` tag and all NIP-09 kind `5` deletions are rejected
    /// unconditionally (default: `false`, permitting mixed-relay operation alongside non-`#h`
    /// events and non-group kind `5` deletions).
    #[must_use]
    pub fn require_group_events(self, require: bool) -> Self;

    /// Reconstructs active groups and non-expired `9009` invites from `store`.
    pub fn build(self) -> Result<Nip29Relay, Nip29Error>;
}
```

`Nip29Relay` implements `fava_relay_server::RelayPolicy` (`on_write`, `on_stored` returning `Result<StoredEffects, String>` with in-memory `Nip29State` mutations deferred into `.on_commit(...)` and gated on `committed.trigger_committed` and `committed.emitted`, acting as a clean no-op on non-`#h` events, `on_req`, `can_read_event`, and `supported_nips() -> &[29]`). All `EventCache` calls inside `async fn on_write` and `async fn on_stored` run inside `tokio::task::spawn_blocking`.

---

## 3. Default Configuration & `DefaultAuthorizer` Rules

- **Defaults**:
  - `default_roles`: `admin` ("Group administrator"), `moderator` ("Group moderator").
  - `creator_roles`: `["admin"]`.
  - `previous_tag_policy`: `PreviousTagPolicy::Ignore`.
  - `delete_group_events_on_delete`: `false`.
  - `require_group_events`: `false` (mixed-relay friendly by default).
  - Builder rejects empty role names in `default_roles` or `creator_roles` (returning `Nip29Error::InvalidConfig`), and rejects `creator_roles` containing a role absent from `default_roles`.
- **`DefaultAuthorizer` rules**:
  - `CreateGroup` (`9007`), `JoinRequest` (`9021`): `WriteDecision::Accept`.
  - `LeaveRequest` (`9022`): `WriteDecision::Accept` if `ctx.actor_is_member`, else `Reject("restricted: not a member of group")`.
  - `PutUser`, `EditMetadata`, `DeleteGroup`, `CreateInvite`, `UpdatePinList`: allowed when `ctx.has_role("admin")`.
  - `DeleteEvent` (`9005`): allowed when `ctx.has_role("admin") || ctx.has_role("moderator")`.
  - `RemoveUser` (`9001`): allowed when `ctx.has_role("admin")`, or when `ctx.has_role("moderator")` and none of the targeted `pubkeys` hold `"admin"`.
  - Any other case: `WriteDecision::Reject("restricted: insufficient group permissions")`.

---

## 4. Tag Formats (`9000`–`9022` & Emitted `39000`–`39005`)

- **Group targeting (`h` tag) & kind `5`**:
  - Client-submitted NIP-09 kind `5` events carrying an `h` tag, or any kind `5` when `require_group_events` is `true`, are rejected in `on_write` with `"restricted: use kind 9005 to delete group events"`.
  - When `require_group_events` is `false` (default) and a kind `5` event carries no `h` tag, `on_write` runs a scoped mixed-relay check: it rejects with `"restricted: use kind 9005 to delete group events"` if any `a` tag targets a group state kind (`39000..=39005`), or if any resolved `e` tag or same-author replaceable/addressable `a` tag target in `store` is authored by `event.pubkey` and is either a group state kind or carries an `h` tag; otherwise the non-group kind `5` deletion is accepted.
  - Management kinds (`9000..=9022`, checked via `is_reserved_management_kind`) always require exactly one distinct non-empty `h` tag (`["h", "<group-id>"]`); unimplemented kinds in `9000..=9022` (such as `9003`, `9004`, `9006`, `9011`–`9020`) are rejected with `"invalid: unsupported NIP-29 management kind {kind}"`.
  - Ordinary events without an `h` tag are accepted when `require_group_events` is `false` (default), or rejected with `"invalid: missing h tag"` when `require_group_events` is `true`.
  - Replaceable and addressable ordinary writes (`event.coordinate()`) in both mixed and dedicated modes check whether the author's existing stored event at that coordinate would be superseded (`supersedes`) and carries any `h` tag absent from the incoming event; if so, `on_write` rejects with `"restricted: use kind 9005 to delete group events"`.
  - `on_write` evaluates authorization (`authorizer`, `restricted`, `closed`) BEFORE `previous`, `roles`, `supported_kinds`, and `9005` target lookups, returning uniform `"restricted: ..."` messages for `hidden` and non-existent groups.
- **Read visibility (`can_read_event`)**:
  - Kind `9008` (`delete-group`) is always hidden (`false`).
  - Group state kinds (`39000`–`39005`): must have `event.pubkey == self.relay_pubkey()`, a valid `d` tag naming an active group, and either `!group.metadata.hidden` or an authenticated member on the connection (non-relay-authored `39000`–`39005` events are always hidden).
  - Kind `9009` (`create-invite`): visible only to authenticated admins of the targeted active group.
  - Non-`#h` events: visible (`true`) for non-management kinds, hidden (`false`) for reserved management kinds (`9000..=9022`).
  - `#h` events: all tagged groups must exist; `private` groups require an authenticated member, and `hidden` groups hide reserved management events (`9000..=9022`) from non-members.
- **Management tag parsing**:
  - `9000` (`PutUser`): >=1 `["p", "<hex-pubkey>", "<role>"...]` tags; empty `""` role cells stripped; roles deduplicated preserving order; rejects invalid hex pubkey or unknown role name not in `group.roles`.
  - `9001` (`RemoveUser`): >=1 `["p", "<hex-pubkey>"]` tags; rejects invalid hex pubkey.
  - `9002` (`EditMetadata`): full metadata tag replacement (`name`, `picture`, `banner`, `about`, `private`/`public`, `restricted`, `hidden`, `closed`/`open`, `livekit`, `supported_kinds`, `parent`, `child`s, and `extra_tags` stripping `d`, `h`, `previous`, `public`, `open`, `expiration`). 1-element `["supported_kinds"]` parses as `Some(vec![])`; rejects non-`u16` `supported_kinds` items and contradictory `private`/`public` or `closed`/`open` pairs (`invalid:`); ignores valueless scalar tags (`["picture"]`, `["name"]`, `["banner"]`, `["about"]`, `["parent"]`, `["child"]`).
  - `9005` (`DeleteEvent`): >=1 `["e", "<hex-event-id>"]` tags; all targets must exist in `store`, carry `["h", group_id]`, and not be kind `39000..=39005`.
  - `9008` (`DeleteGroup`): deletes `39000..=39005` via `delete_ids` only; always deletes + `mark_deleted` all `9009` invites for `group_id`; if `private || hidden || delete_group_events_on_delete`, deletes + `mark_deleted` all `#h = group_id` events except `event.id` (the `9008` trigger itself).
  - `9009` (`CreateInvite`): single distinct non-empty `["code", "<non-empty-code>"]` tag (rejects multiple distinct `code` tags with `invalid:`) + optional NIP-40 `["expiration", "<secs>"]` (rejects malformed `expiration` tags with `invalid:`). `GroupSnapshot::active_invites` filters expired invites.
  - `9010` (`UpdatePinList`): zero or more `["e", "<hex-id>", ...]` and `["a", "<kind>:<pubkey>:<d>", ...]` tags in order, reading `tag.content()` (index 1) so relay hints in index 2 work.
  - `9021` (`JoinRequest`): optional `["code", "<invite-code>"]`.
  - `previous` tags (when `PreviousTagPolicy != Ignore`): rejects empty `["previous"]` tags (`invalid:`); multi-`h` ordinary events check each prefix against at least one tagged group (and for `Require`, each non-empty tagged group needs >=1 matching prefix).
- **Emitted state events (signed by `signer` with monotonic `created_at`)**:
  - `39000`: `["d", group_id]`, scalar tags (`name`, `picture`, `banner`, `about`), `["private"]` or `["public"]`, optional `["restricted"]`, `["hidden"]`, `["closed"]` or `["open"]`, optional `["livekit"]`, optional `["supported_kinds", ...]`, optional `["parent", ...]`, ordered `["child", ...]`s, `extra_tags`.
  - `39001`: `["d", group_id]`, plus `["p", "<pubkey>", "<role1>", ...]` for each member with non-empty roles.
  - `39002`: `["d", group_id]`, plus `["p", "<pubkey>"]` for each member (including admins).
  - `39003`: `["d", group_id]`, plus `["role", name]` or `["role", name, desc]` for each `RoleDefinition`.
  - `39005`: `["d", group_id]`, plus `["e", "<id>"]` and `["a", "<coord>"]` in `group.pins` order.

---

## 5. Machine-Readable NIP-01 Reason Prefixes

| Rejection Case | Wire Response | Prefix |
| --- | --- | --- |
| Client-submitted kind `39000`–`39005`, NIP-09 kind `5` with `h` tag / targeting group events / when `require_group_events` is `true`, or non-`#h` / cross-group replaceable/addressable overwrite of an `#h` event (`"restricted: use kind 9005 to delete group events"`) | `OK false` | `restricted:` |
| Missing `h` tag (management events, or ordinary events when `require_group_events` is `true`), multi-group management event, malformed `p`/`e`/`a`/`code`/`expiration`/`previous` tags, contradictory `9002` flags or non-`u16` `supported_kinds`, multiple distinct `9009` `code` tags, empty `["previous"]` tag, unknown role, target not found | `OK false` | `invalid:` |
| Unknown `previous` event prefix or missing required `previous` tag | `OK false` | `invalid:` |
| Re-creating existing group (`9007`, distinct event ID) or `9021` when already a member | `OK false` | `duplicate:` |
| Re-submitting already-stored identical `event.id` | `OK true` | `duplicate:` |
| Non-existent or unauthorized `hidden` group (uniform message), `restricted` non-member write, disallowed `supported_kinds`, `closed` missing/bad invite, unauthorized actor, `9005` target outside group, `9022` non-member | `OK false` | `restricted:` |
| `store` read error during `on_write` or signing/storage failure in `on_stored` | `OK false` | `error:` |
| Unambiguous `#h` `REQ` to `private && !hidden` group (unauthenticated on auth-enabled relay) | `CLOSED` | `auth-required:` |
| Unambiguous `#h` `REQ` to `private && !hidden` group (authenticated non-member, or auth disabled on relay) | `CLOSED` | `restricted:` |
