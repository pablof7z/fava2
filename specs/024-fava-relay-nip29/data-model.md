# Data Model: NIP-29 Relay Support (`fava-relay-nip29`)

**Feature**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)

Canonical entities, validation rules, state transitions, flag visibility matrix, and lock ordering across `fava-relay-server` and `fava-relay-nip29`.

---

## 1. `fava-relay-server` Hook Entities

### 1.1 `WriteEffects` (`fava-relay-server`)
- **Fields**:
  - `pub emit: Vec<Event>` — signed relay-generated events to verify, admit, and broadcast after the triggering client event succeeds.
  - `pub delete_ids: Vec<EventId>` — exact event IDs to hard-delete from `EventCache`.
  - `pub mark_deleted: Vec<DeletionTarget>` — deletion tombstones to resolve via `resolve_deletions` and record in `EventCache`.
- **Trait addition on `RelayPolicy`**:
  - `async fn on_stored(&self, _ctx: &ConnectionContext, _event: &Event) -> Result<WriteEffects, String>` (default `Ok(WriteEffects::default())`).
  - `fn supported_nips(&self) -> &[u16]` (default `&[]`).

### 1.2 Stored `EVENT` Admission Pipeline & Lock Ordering
```text
Client EVENT
  ├─ kind == 22242 -> OK false "invalid: ..."
  ├─ verify_event(&event, VerifyTrust::Untrusted) -> Err => OK false "invalid: ..."
  ├─ is_ephemeral(event.kind):
  │    ├─ policy.on_write(&ctx, &event).await -> Reject => OK false
  │    ├─ expired(&event, now) => OK false "invalid: ..."
  │    └─ hub.write().await.broadcast(..) -> OK true ""
  └─ stored (non-ephemeral):
       acquire admission = ServerState.admission.lock().await
         ├─ policy.on_write(&ctx, &event).await -> Reject(r) => drop admission, OK false r
         ├─ prepare_stored_event(store, event).await -> PreparedAdmission (no write yet)
         ├─ if PreparedAdmission::Ready(trigger_change):
         │    1. match policy.on_stored(&ctx, &event).await:
         │         Err(msg) => drop admission, OK false msg (skip commit & broadcast)
         │         Ok(effects) =>
         │           a. commit trigger_change + apply effects.delete_ids + resolved effects.mark_deleted
         │           b. hub.write().await.broadcast(event, policy)
         │           c. for emitted in effects.emit:
         │                verify_event (non-22242) -> (ephemeral? check expiry & broadcast : admit_stored_event == Stored -> hub.write().await.broadcast)
         └─ drop admission -> OK outcome.ok_reply()
```

**Lock Ordering Rules** (zero lock cycles, zero locks held across `.await`):
- `ServerState.admission` (`tokio::sync::Mutex`) -> `Nip29Relay.state` (`std::sync::RwLock`, released before any `.await`).
- `ServerState.admission` (`tokio::sync::Mutex`) -> `ServerState.hub` (`tokio::sync::RwLock`) -> `Nip29Relay.state` (`std::sync::RwLock`, read-only inside `can_read_event`).
- `Nip29Relay.state` NEVER acquires `admission` or `hub`, and NEVER performs `Signer::signature(...).await` while locked.

---

## 2. `fava-relay-nip29` Domain Entities

### 2.1 Configuration & Policy Types
- **`RoleDefinition`**:
  - `pub name: String` (non-empty role label, e.g. `"admin"`, `"moderator"`)
  - `pub description: Option<String>`
- **`PreviousTagPolicy`** (`#[derive(Default)]`):
  - `Ignore` *(default)* — ignores `previous` tags.
  - `VerifyKnown` — permits absent `previous` tags; when present, rejects empty `["previous"]` tags and requires every value to be a valid 8-hex-char prefix of a known event in that group (for multi-`h` ordinary events, each prefix must match at least one tagged group).
  - `Require` — requires at least one valid known `previous` prefix once the group has prior known events (exempting `CreateGroup` `9007`; for multi-`h` ordinary events, each non-empty tagged group needs >=1 matching prefix).
- **`Nip29Error`**:
  - Manual `Display`, `std::error::Error`, and `From<CacheError>` (no `thiserror`): storage failure (`CacheError`), invalid builder configuration (e.g., empty role name), or malformed persisted state if unrecoverable.

### 2.2 Group State (`GroupMetadata`, `PinTarget`, `GroupSnapshot`, Internal `GroupState`)
- **`GroupMetadata`** (1-to-1 with `fava-simple-groups::SimpleGroupMetadata`):
  - `pub name: Option<String>`
  - `pub picture: Option<String>`
  - `pub banner: Option<String>`
  - `pub about: Option<String>`
  - `pub private: bool`
  - `pub restricted: bool`
  - `pub hidden: bool`
  - `pub closed: bool`
  - `pub livekit: bool`
  - `pub supported_kinds: Option<Vec<u16>>` (`None` = all ordinary kinds permitted; `Some(vec![])` = no ordinary kinds permitted)
  - `pub parent: Option<String>`
  - `pub children: Vec<String>` (ordered)
  - `pub extra_tags: Vec<Tag>` (unknown tags preserved on `9002` -> `39000`, excluding `"d"`, `"h"`, `"previous"`, `"public"`, `"open"`, `"expiration"`, and recognized scalar/flag tags)
- **`PinTarget`**:
  - `Event(EventId)`
  - `Coordinate(Coordinate)`
- **`GroupSnapshot`** (returned by `Nip29Relay::group` / `groups` and exposed in `ActionContext`):
  - `pub id: String`
  - `pub metadata: GroupMetadata`
  - `pub roles: Vec<RoleDefinition>`
  - `pub members: BTreeMap<PublicKey, Vec<String>>` (each member mapped to ordered role labels; admins are members whose role list is non-empty)
  - `pub pins: Vec<PinTarget>`
  - `pub active_invites: BTreeSet<String>` (non-expired active invite codes, filtered against current time when building the snapshot)
- **Internal `GroupState` extras**:
  - `invites: HashMap<EventId, InviteEntry>` (`code: String`, `expires_at: Option<Timestamp>`) so `9005` revoking a `9009` event ID drops the invite cleanly, and `9021` prunes/ignores expired codes (`expires_at < now`).
  - `last_emitted_at: Timestamp` — monotonic ceiling ensuring every emitted `39000`–`39005` has `created_at = max(now, last_emitted_at + 1)`.
  - `known_prefixes: HashSet<[u8; 4]>` — 4-byte ID prefixes of all events admitted for this group (including `39000`–`39005`), used when `PreviousTagPolicy != Ignore`.
  - **In `Nip29State`**: `retired_watermarks: HashMap<String, Timestamp>` — retains the highest `last_emitted_at` of deleted groups in memory so recreating a deleted group via `9007` continues monotonically (supplemented by querying `store.latest` across `39000..=39005` on `9007` for restart safety).

### 2.3 Actions & Authorization (`Nip29Action`, `ActionContext`, `ActionAuthorizer`)
- **`PutUserTarget`**: `{ pub pubkey: PublicKey, pub roles: Vec<String> }`
- **`Nip29Action`**:
  - `PutUser { group_id: String, targets: Vec<PutUserTarget> }` (`9000`)
  - `RemoveUser { group_id: String, pubkeys: Vec<PublicKey> }` (`9001`)
  - `EditMetadata { group_id: String, metadata: GroupMetadata }` (`9002`)
  - `DeleteEvent { group_id: String, event_ids: Vec<EventId> }` (`9005`)
  - `CreateGroup { group_id: String }` (`9007`)
  - `DeleteGroup { group_id: String }` (`9008`)
  - `CreateInvite { group_id: String, code: String, expires_at: Option<Timestamp> }` (`9009`)
  - `UpdatePinList { group_id: String, pins: Vec<PinTarget> }` (`9010`)
  - `JoinRequest { group_id: String, code: Option<String> }` (`9021`)
  - `LeaveRequest { group_id: String }` (`9022`)
- **`ActionContext<'a>`**:
  - `pub group: Option<&'a GroupSnapshot>` (`None` for `CreateGroup`, `Some` for existing groups)
  - `pub actor: PublicKey`
  - `pub actor_roles: &'a [String]`
  - `pub actor_is_member: bool`
  - `pub action: &'a Nip29Action`
  - `pub event: &'a Event`
  - `pub connection: &'a ConnectionContext`
  - Helpers: `has_role(&str) -> bool`, `is_member() -> bool`.

---

## 3. State Transitions & Access Matrix

### 3.1 Management Action State Transitions

| Kind | Action | Preconditions (`on_write`) | State Mutation & Emitted Events (`on_stored`) |
|---|---|---|---|
| `9007` | `CreateGroup` | Single non-empty `h`, group absent, authorizer allows | Create `GroupState` with creator holding `creator_roles`; raise `last_emitted_at` above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` across `39000..=39005`; emit `39000`, `39001`, `39002`, `39003` |
| `9008` | `DeleteGroup` | Group exists, authorizer allows, `previous` valid | Remove `GroupState` (store `last_emitted_at` in `retired_watermarks`); `delete_ids` = stored `39000..=39005` (only `delete_ids`); always delete + `mark_deleted` all `9009` invites; if `private \|\| hidden \|\| delete_group_events_on_delete`, delete + `mark_deleted` all `#h = group_id` events except `event.id` |
| `9000` | `PutUser` | Group exists, authorizer allows, `previous` valid, >=1 valid `p`, all non-empty roles exist in `group.roles` | Upsert `(pubkey, roles)` in `members`; emit `39001` if admin roster/roles changed, `39002` if member set changed |
| `9001` | `RemoveUser` | Group exists, authorizer allows, `previous` valid, >=1 valid `p` | Remove each `pubkey` from `members`; emit `39002` if member set changed, `39001` if any removed pubkey held roles |
| `9002` | `EditMetadata` | Group exists, authorizer allows, `previous` valid, valid metadata tags (no contradictory `private`/`public` or `closed`/`open`, valid `u16` `supported_kinds`) | Replace `group.metadata` completely; emit `39000` |
| `9005` | `DeleteEvent` | Group exists, authorizer allows, `previous` valid, >=1 valid `e`, every target exists in `store` with `h == group_id` and `kind` not in `39000..=39005` | `delete_ids` + `mark_deleted` (`DeletionTarget::Id { id, author: target.pubkey }`); remove any matching `9009` invite; if any deleted ID was pinned, prune from `pins` and emit `39005` |
| `9009` | `CreateInvite` | Group exists, authorizer allows, `previous` valid, single distinct non-empty `code` tag, valid optional `expiration` | Record `InviteEntry { code, expires_at }` keyed by `event.id` |
| `9010` | `UpdatePinList` | Group exists, authorizer allows, `previous` valid, valid `e`/`a` tags (reading `tag.content()` index 1 so relay hints in index 2 work) | Replace `group.pins` in order; emit `39005` |
| `9021` | `JoinRequest` | Group exists, actor not already a member, authorizer allows, if `closed` then valid non-expired `code` in `invites`, `previous` valid | Insert `(actor, [])` into `members`; emit `39002` |
| `9022` | `LeaveRequest` | Group exists, actor is a member, authorizer allows, `previous` valid | Remove `actor` from `members`; emit `39002` (and `39001` if actor held roles) |

Note: `on_write` always rejects NIP-09 kind `5` (`"restricted: use kind 9005 to delete group events"`), checks authorization (`authorizer`, `restricted`, `closed`) BEFORE `previous`, `roles`, `supported_kinds`, and `9005` target lookups, and returns uniform `"restricted: ..."` errors for `hidden` and non-existent groups. All `EventCache` calls in `on_write` and `on_stored` run inside `tokio::task::spawn_blocking`.

### 3.2 Access Control Flag Matrix

| Event / Operation | `private` | `hidden` | `restricted` | `closed` |
|---|---|---|---|---|
| Read `39000`–`39005` (`can_read_event`) | Allowed *(metadata stays readable unless `hidden`)* | **Member-only via NIP-42** *(non-members omitted silently, no `on_req` error)* | Allowed | Allowed |
| Read `#h` events (`can_read_event`) | **Member-only via NIP-42** *(checked across every tagged `private` group; fails closed `false` if any tagged group is absent)* | **Management kinds (`9000`–`9022`) member-only via NIP-42**; ordinary `#h` allowed unless also `private` *(fails closed `false` if group is absent)* | Allowed *(fails closed `false` if group is absent)* | Allowed *(fails closed `false` if group is absent)* |
| Unambiguous `#h` `REQ` (`on_req`) | **Fast-fail `CLOSED` only if `!hidden`** (`auth-required:` if challenge issued & unauth; else `restricted:`) | **Never fast-fails** *(empty + `EOSE`)* | Allowed | Allowed |
| Read `9009` invite (`can_read_event`) | **Current authenticated admins only** via NIP-42 *(not ex-admin authors)* | **Current authenticated admins only** via NIP-42 | **Current authenticated admins only** via NIP-42 | **Current authenticated admins only** via NIP-42 |
| Write ordinary `#h` event (`on_write`) | Allowed *(unless also `restricted`)* | Allowed *(unless also `restricted`)* | **Member-only** (`event.pubkey` in `group.members`) | Allowed *(unless also `restricted`)* |
| Write `9021` join request (`on_write`) | Allowed *(unless also `closed`)* | Allowed *(unless also `closed`)* | Allowed *(unless also `closed`)* | **Requires valid `9009` `code`** |

---

## 4. Startup State Reconstruction (`Nip29Relay::build`)

1. Query `store` with `.authors([relay_pubkey]).kinds([39000..=39005]).limit(usize::MAX)`.
2. Reconstruct each active group by `d` tag (`group_id`):
   - Metadata from `39000` (if missing `39000` when `39001`–`39003` exist, default `GroupMetadata`).
   - Role definitions from `39003` (or `default_roles` if `39003` absent).
   - Members from `39002` merged with admin roles from `39001`.
   - Pins from `39005`.
   - `last_emitted_at` = maximum `created_at` across the group's loaded `39000`–`39005` events.
3. Query `store` with `.kinds([9009]).limit(usize::MAX)`: attach each non-expired invite with a valid `h` tag and `code` tag to its active group (ignoring orphaned invites of deleted groups).
4. If `previous_tag_policy != PreviousTagPolicy::Ignore` and `!groups.is_empty()`: query `#h` events for active group IDs with `.limit(usize::MAX)` and seed each group's `known_prefixes` alongside its `39000`–`39005` event IDs.
