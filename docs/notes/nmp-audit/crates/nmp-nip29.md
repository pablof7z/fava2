[← Top](../README.md) | [← Domain](../domains/protocols-and-builders.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: `nmp-nip29`

| Field | Value |
|---|---|
| **NMP crate** | `nmp-nip29` (3,726 LOC across 14 files) |
| **`fava2` counterparts** | `fava-simple-groups` (859 core LOC + 70 LOC UniFFI), `fava-nip51` |
| **Verdict** | `fava-simple-groups` 4× smaller, reactive, and encrypted; 6 verified fixes in [Plan 011](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md) |

## Contents
- [Side-by-Side](#side-by-side)
- [Actionable Fixes (Plan 011)](#actionable-fixes-plan-011)
- [Where `fava-simple-groups` Is Strictly Better](#where-fava-simple-groups-is-strictly-better)
- [Deliberately Rejected / Superseded](#deliberately-rejected--superseded)

---

## Side-by-Side

| Area | `nmp-nip29` | `fava-simple-groups` |
|---|---|---|
| **Identity & scope** | Opaque `RelayScope` / `Group` / `Groups` (no getters; allows empty `id`, `scope.rs:123-125`) | `SimpleGroup::new(id, relays)` rejects empty `id`/relays, exposes `id()`/`relays()` (`lib.rs:64-97`) |
| **Context & writes** | Refuses drafts with existing `h` (`context.rs:211-217`); explicit `author` + immediate publish (`group.rs:210-336`) | `SimpleGroupPublish::publish` idempotently adds missing `h`, handles single & multi-group, returns `PublishBuilder` (`lib.rs:178-223`) |
| **Management (9000–9022)** | 9 ops (no 9010); 9002 emits `["public"]`/`["open"]`; 9007 takes `parent`; 1 role only | 10 ops incl. 9010 pins (`SimpleGroupPin`); multi-role `put_user`; editable drafts; **missing 9002 `public`/`open` flags** |
| **State (39000–39005)** | 39000 decodes only `name`/`about`/`picture`; 1 role only (filters `""`); bespoke `GroupObservation`/`HostRecords` | Full 39000 metadata (`metadata.rs:9-75`); multi-role `SimpleGroupAdmin` (**keeps `""` roles**); per-relay `(RelayUrl, LiveQuery)` for admins/members |
| **Discovery** | Custom `GroupPredicate`/`GroupIds` AST with wire `#p` pushdown (`discovery.rs:102-124`) | Native `LiveQuery<(PublicKey, SimpleGroup)>` (`composition.rs:1-105`), composes with `fava-follows` & `fava-feed`; **lacks wire `#p` pushdown** |
| **Kind 10009 list** | Public-only reader (`has_private_content`) + 398-LOC `GroupListMaterializer` with canonical `RelayUrl` match (`group_list_writes.rs:380-397`) | Public + encrypted (NIP-44/NIP-04) via `fava-nip51` (`list.rs:8-147`), 0 registration; **raw string URL match, 2-cell prefix bug, flattened `None`** |
| **Errors** | **9** custom error enums | **0** custom error enums (`ParseError` on `SimpleGroup::new`) |

---

## Actionable Fixes ([Plan `011`](../../../../specs/011-simple-groups-and-nip51-correctness/plan.md))

### 1. Kind-9002 `edit_metadata`: emit `["public"]`/`["open"]` on `false` & strip opposing marker
- **Where:** `crates/fava-simple-groups/src/metadata.rs:120-138, 167-173`; `tests.rs:187-205`.
- **Bug:** `.private(false)` / `.closed(false)` omits the tag instead of emitting `["public"]` / `["open"]` (required by `relay29` to clear flags: `nmp-nip29/src/operations.rs:156-214`). Calling `.private(true)` over metadata carrying `["public"]` leaves both `["public"]` and `["private"]` in the event (same for `["open"]` + `["closed"]`).
- **Fix:** Replace both `"private"`/`"public"` via `toggle("private", "public", value)` and `"closed"`/`"open"` via `toggle("closed", "open", value)`.
- **Croissant probe gate:** Leave `restricted`/`hidden` and kind-9007 `["parent", id]` vs kind-9002 `parent` (`lib.rs:129-131`, `metadata.rs:159-161`, `nmp-nip29/src/operations.rs:321-361`) unchanged until probed against the deployed Croissant binary (`examples/fava-groups/relay/README.md:11-12`).

### 2. Canonical `RelayUrl` matching in `fava-simple-groups::List`
- **Where:** `crates/fava-simple-groups/src/list.rs:23-72, 133-139`; `crates/fava-primitives/src/relay_url.rs:45-59`.
- **Bug:** `RelayUrl::as_str()` preserves trailing slashes while `RelayUrl::eq` normalizes them. An existing `["group", "pizza", "wss://pizza.example/"]` (or uppercase host) causes `add_group` to duplicate and `remove_group` to miss.
- **Fix:** Match `group` and `r` rows by parsed `RelayUrl` equality using `fava-nip51`'s new `*_matching` helpers, and emit canonical URL strings.

### 3. Fix `fava-nip51::matches` symmetric prefix bug
- **Where:** `crates/fava-nip51/src/lib.rs:188-191`; `crates/fava-simple-groups/src/tests.rs:295, 327`.
- **Bug:** `item.starts_with(tag) || (item.len() > 1 && tag.starts_with(item))` causes malformed 2-cell `["group", "pizza"]` to match 3-cell `["group", "pizza", "wss://pizza.example"]`, blocking `add_group` and deleting the malformed row on `remove_group` (and breaks differing relay hints on single-letter tags — see [`nmp-bookmarks.md`](nmp-bookmarks.md)).
- **Fix:** Single-letter tags compare `item[..2] == tag[..2]`; multi-letter tags compare one-way `item.starts_with(tag)` only.

### 4. Preserve `Option` for unknown private items in `fava-simple-groups::List`
- **Where:** `crates/fava-simple-groups/src/list.rs:8, 75-96`; `crates/fava-nip51/src/lib.rs:109-111`.
- **Bug:** `List::rows()` flattens `private_items() == None` into `[]`, violating `docs/specs/nip51.md:204-207` (A9).
- **Fix:** Keep `groups()`/`relays()` public-only and add `private_groups() -> Option<Vec<SimpleGroup>>` and `private_relays() -> Option<Vec<RelayUrl>>` (updating REPL bindings & showcases in the same PR).

### 5. Push `#p` filter down to the wire in `simple_groups_admined_by` / `simple_groups_membered_by`
- **Where:** `crates/fava-simple-groups/src/composition.rs:12-48`.
- **Bug:** Sends unfiltered `Filter::new().kinds(kind)` to each host and filters client-side, risking relay default-cap truncation (`docs/notes/simple-group-composition.md:118-119`).
- **Fix:** Add `.pubkeys(people)` on each per-host subscription while retaining outer `.intersect_by(people, ...)` and discovery-context binding isolation.

### 6. Filter empty `""` admin roles
- **Where:** `crates/fava-simple-groups/src/reads.rs:116`.
- **Fix:** Filter `!role.is_empty()` from `tag.as_slice()[2..]`.

*(Informational / deferred: whole-event per-relay metadata disagreement remains deferred per user ruling `docs/specs/protocols.md:919-938` and `docs/notes/relay-specific-current-versions.md`.)*

---

## Where `fava-simple-groups` Is Strictly Better

- **4× smaller (859 vs 3,726 LOC), 0 registration, 0 custom error enums.**
- **Reactive cross-crate composition (`composition.rs:1-105`):** `follows -> saved/admin/member -> metadata & Feed` dynamically tracks changes (still open as `#1396` in NMP).
- **Full public + encrypted kind-10009 editing** via `fava-nip51` + `fava-signer` (public-only in `nmp-nip29`).
- **Editable drafts for all 10 admin ops + kind-9010 pins + multi-role support + full kind-39000 decoding** + thin 70-LOC iOS UniFFI proof (`docs/measurements/nip29-iphone-proof.md`).
- **Native `only_on_relays` isolation** shows pending local publications without `CacheMode::Strict` plumbing.

---

## Deliberately Rejected / Superseded

| NMP Mechanism | Ruling / Evidence |
|---|---|
| `RelayScope`, `on(hosts)`, opaque `Groups`, non-`SimpleGroup` naming | Rejected (`docs/specs/protocols.md:565-590, 619-624, 845`). |
| `GroupPredicate`/`GroupIds` AST, `GroupObservation`, `Evidence` vocabulary | Rejected (`docs/specs/protocols.md:274, 288, 479, 499`; `docs/notes/simple-group-composition.md`). |
| 9 custom error enums, query/context over-validation (`CallerSuppliedContext`, etc.) | Rejected (`docs/specs/protocols.md:475-477, 606, 728, 826, 890-891`). |
| Explicit `author: PublicKey` + immediate-publish admin methods | Rejected (`docs/specs/protocols.md:135, 139, 307, 719`). |
| Kind-10009 `GroupListMaterializer` & startup registration | Rejected (`docs/specs/protocols.md:488, 509-531`, `docs/specs/boundaries.md:495`). |
| `previous` tags, `malformed_item_count`, `validate_context` | Skipped/superseded (`docs/specs/protocols.md:773, 1116-1119, 1307`). |
