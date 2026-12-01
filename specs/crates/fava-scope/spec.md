# Feature Specification: `fava-scope`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-scope`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus Claude session archives `db811207-3f40-4f03-ae87-698c2e5b1d16.jsonl`, `9e90f901-5bdb-40c9-88b9-ba955dd78388.jsonl`, `58f13296-a5d0-471a-b537-0b93a8c45981.jsonl`, `e36bbda3-6238-472d-bd71-66d4fcfde555.jsonl`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-scope` owns the immutable resolved operation context (`Scope`) and operation identity (`Session`) passed from `fava` to owner crates (`fava-subscriptions`, `fava-publications`, `fava-events`). Apps never build `Scope` directly: `fava`'s operation builders (`subscribe`, `publish`, `query`) chain settings (`with_session`, `on_relays`, `only_on_relays`, `use_relays`, `skip_cache`) and resolve a `Scope` when the operation starts.

- **Owns**:
  - `Session`: who an operation acts as — either a signer (`Session::Signer(Arc<dyn Signer>)`) that signs and exposes its public key, or a read-only public key (`Session::ReadOnly(PublicKey)`) that acts as that key with no signer.
  - `Scope`: one plain, immutable value holding `session`, `uses_relays`, additive `on_relays`, and optional `exclusive_relays` (fixed `RelayUrl` sets), composed through value-consuming `with_*` builders and inspected through getters and derived policy projections (`work_relays()`, `uses_routers()`, `has_delivery_path()`).
  - Swift UniFFI projection of `Session` (`Session.signer(signer:)`, `Session.readOnly(key:)`, `Session.publicKey()`) behind the `uniffi` feature.
- **Does NOT own**:
  - **`skip_cache()`**: Owned by `fava`'s `SubscribeBuilder` and `LiveQuery` (passed as `backfill: bool` to `fava-observations`). `cache` was removed from `Scope` on 2026-10-17, and when Pablo restored cache-skipping as `skip_cache()` on 2026-11-02 it stayed off `Scope`.
  - **App-facing operation builders and nested-query layering**: `SubscribeBuilder`, `PublishBuilder`, `QueryBuilder`, `LiveQuery`, and their chained `on_relays` / `only_on_relays` / `use_relays` / `with_session` / `skip_cache` layering live in `fava`.
  - **App-wide relay defaults**: Explicitly eliminated on 2026-11-02 (`Fava::apply`, `Fava::defaults`, `Scope::root`, `Scoped` handles, and partial `Setting<T>` merging were removed). App-configured relays belong to routers (`fava-router-app`).
  - **Session persistence, login state, or signer/account registry**: `fava-scope` holds no registry, no lookup, and no persistence. Current logged-in session (`log_in`, `log_out`, `current_pubkey`) lives in `fava`; signer implementations live in `fava-signer` / `fava-signer-local`.
  - **Refusal errors and runtime execution**: `fava-scope` computes `has_delivery_path()` and `signer()`; `fava-publications` and `fava` enforce `PublishError::NoDeliveryPath` and `SignError::NoSigner`, and `fava-routing` / `fava-subscriptions` / `fava-observations` execute relay and cache work.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-08-17 18:50 | `digdig` `9449/transcript^10` (`8cd692be-4e6d-425e-98e9-cd119b476aea`) | `nmp` | A set of relays is a plain collection, not a bespoke `RelayScope` wrapper type. |
| 2026-09-11 14:10 | `digdig` `794/transcript^8358` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Shared scope carries relay-work switch, target relays, exclusivity, and identity across store/events/publications. (Cache toggle later removed from `Scope` 2026-10-17.) |
| 2026-09-12 09:19 | `digdig` `794/transcript^9785` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | No recent-relay-check / freshness field on `Scope` (reconfirmed 2026-10-28 in `e04fdd86`). |
| 2026-09-15 10:54 | `digdig` `1190/transcript^108` (`01a0a489-86fd-7592-9c25-e355658fb1c9`) | `fava-new` | Reject `NetworkPolicy` / `VisibilityPolicy` wrappers; the relay switch is simply "use relays for this or not". |
| 2026-09-17 08:03 | `digdig` `1048/transcript^7` (`01a0ae58-7d0a-7281-86ac-7a843a157888`) | `fava-new` | Keep policy simple without inventing new relay wrapper types. |
| 2026-09-17 09:45 | `digdig` `1049/transcript^678` (`01a0ae59-65f8-7c20-bc45-c99c9725893e`) | `fava-new` | Relays in a scope are always plain `RelayUrl` values, never live relay objects. |
| 2026-09-17 10:09–10:27 | `digdig` `1049/transcript^792`, `^930` | `fava-new` | Name the additive relay array `on_relays`; `exclusive_relays` works standalone without repeating `on_relays`; `relays: false` with `exclusive_relays` passively observes without creating REQs. |
| 2026-09-17 15:01–15:25 | `digdig` `1193/transcript^360`, `^503` (`01a0af10-907f-765a-af35-b12fc1d4da15`) | `fava-new` | No live/reactive relays in scopes (fixed values only); no separate `WriteRelays` / `ReadRelay` types. |
| 2026-09-18 14:10 | `digdig` `1193/transcript^1827` (`01a0af10-907f-765a-af35-b12fc1d4da15`) | `fava-new` | Publishing with `relays=false` or no target relays and no routing has no delivery path and must error (no local-only publication). |
| 2026-10-07 08:30 | `digdig` `5/transcript^4044`, `^4051` | `fava-new` | **Supersedes `routing` boolean and conflict error**: `on_relays` is additive to routers for both reads and writes; `exclusive_relays` suppresses routers ("exclusive relays win; remove the rejection"). |
| 2026-10-17 10:53 | Codex session `01a14395-48ee-7860-adb6-e985684bd03c` (`docs/specs/scope.md` L762) | `fava-new` | Removes `cache` field from `Scope`. |
| 2026-10-28 10:22–10:33 | Claude archive `db811207-3f40-4f03-ae87-698c2e5b1d16.jsonl` L646, L763 | `fava-new` | **Supersedes mixed read-admission union**: `exclusive_relays` clears `on_relays` and is the complete read admission set; expose Rust-idiomatic getters and `with_*` setters. |
| 2026-10-28 11:01 | Claude archive `9e90f901-5bdb-40c9-88b9-ba955dd78388.jsonl` L10 | `fava-new` | **Supersedes signer lookup/account registry**: scopes carry the signer directly ("scopes are told 'use this signer', so there's no 'lookup'"). |
| 2026-11-02 08:37 | Claude archive `58f13296-a5d0-471a-b537-0b93a8c45981.jsonl` L10 | `fava-new` | Add read-only session support from the point of view of an `npub` (`PublicKey` without a signer). |
| 2026-11-02 12:10–19:13 | `digdig` `48994/transcript^312`, `^419`, `^465`, `^511`, `^550` (`e36bbda3-6238-472d-bd71-66d4fcfde555.jsonl` L330–L585) | `fava-new` | **Supersedes `Scoped` handles, `Fava::apply`, `Scope::root`, and "accounts"**: drop `scoped()` handles in favor of chained operation builders (`on_relays`, `only_on_relays`, `use_relays`, `skip_cache`); no app-wide relay defaults (routers do that); name the identity type `Session`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-scope/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Represent operation identity as a signer or read-only session on an immutable scope (Priority: P1)

An operation context starts with no session, relay work on, and routing enabled, and can carry either a signing `Session` (a signer object held directly, with no registry lookup) or a read-only `Session` (a bare public key with no signer). Deriving a modified scope from an existing scope produces a new value without mutating the original.

**Why this priority**: Distinguishing signing sessions from read-only public-key sessions on an immutable value is the core identity contract consumed by `fava`, `fava-subscriptions`, and `fava-publications`.

**Independent Test**: Build default, signer-backed, and read-only scopes, read back `session()`, `signer()`, and `public_key()`, and verify cloning and deriving a variant leaves the original scope unchanged.

**Acceptance Scenarios** (`crates/fava-scope/tests/features/sessions.feature`):

1. **Given** a default scope, **Then** it has no session and no signer, relay work is enabled, router discovery is enabled, `on_relays` is empty, `work_relays` is empty, read admission is unrestricted, and it has a delivery path. *(Maps to `FR-001`)*
2. **Given** a default scope, **When** alice's signer session is attached, **Then** the scope's session public key is `alice`, it provides a signer, and that signer's public key is `alice`. *(Maps to `FR-002`)*
3. **Given** a default scope, **When** bob's read-only public key session is attached, **Then** the scope's session public key is `bob` and it provides no signer. *(Maps to `FR-002`)*
4. **Given** a base scope with alice's signer session and additive relay `wss://one.example`, **When** a derived scope replaces the session with bob's read-only public key and sets exclusive relay `wss://two.example`, **Then** the derived scope has bob's read-only session, no signer, exclusive relay `wss://two.example`, and routers disabled, while the base scope still has alice's signer session, additive relay `wss://one.example`, routers enabled, and unrestricted read admission. *(Maps to `FR-002`, `FR-007`)*

---

### User Story 2 - Compose additive vs exclusive relay targets without a separate routing flag (Priority: P1)

An operation either adds explicit `RelayUrl` destinations alongside router discovery (`with_on_relays`, leaving read admission unrestricted) or constrains both network work and read admission to an explicit complete relay set (`with_exclusive_relays`, which suppresses routers and clears any prior `on_relays`).

**Why this priority**: Unifying additive explicit relays and router-suppressing exclusive relays without a separate routing flag or conflict error is the central relay-selection rule Pablo established on 2026-10-07 and refined on 2026-10-28.

**Independent Test**: Construct scopes with `with_on_relays`, with `with_exclusive_relays` after `with_on_relays`, and with an empty `with_exclusive_relays`, asserting `on_relays()`, `exclusive_relays()`, `work_relays()`, `uses_routers()`, and `has_delivery_path()`.

**Acceptance Scenarios** (`crates/fava-scope/tests/features/relay_policy.feature`):

1. **Given** a default scope, **When** additive relays `wss://one.example` and `wss://two.example` are set, **Then** `on_relays` and `work_relays` are `wss://one.example` and `wss://two.example`, router discovery is enabled, read admission is unrestricted, and it has a delivery path. *(Maps to `FR-003`)*
2. **Given** a default scope with additive relay `wss://one.example`, **When** exclusive relays `wss://two.example` and `wss://three.example` are set, **Then** `on_relays` is cleared, `work_relays` and read admission are `wss://two.example` and `wss://three.example`, router discovery is disabled, and it has a delivery path. *(Maps to `FR-004`)*
3. **Given** a default scope, **When** an empty exclusive relay set is set, **Then** `work_relays` is empty, read admission is the empty relay set, router discovery is disabled, and it has no delivery path. *(Maps to `FR-004`, `FR-006`)*

---

### User Story 3 - Disable relay work for passive observation while preventing local-only publication (Priority: P1)

Disabling relay work (`with_use_relays(false)`) stops both REQ creation and router discovery and reports no publication delivery path (so publishing rejects local-only publication), while keeping read admission intact so a passive subscription can still filter incoming events to an exclusive relay set.

**Why this priority**: Passive cache/live observation (`use_relays(false)`) and rejecting publications with no delivery path are explicit user-authored requirements across subscriptions and publications.

**Independent Test**: Build scopes with `with_use_relays(false)` both alone and combined with `with_exclusive_relays`, verifying `uses_relays()`, `uses_routers()`, `has_delivery_path()`, and `exclusive_relays()`.

**Acceptance Scenarios** (`crates/fava-scope/tests/features/relay_policy.feature`):

1. **Given** a default scope, **When** relay work is disabled, **Then** relay work is disabled, router discovery is disabled, read admission is unrestricted, and it has no delivery path. *(Maps to `FR-005`, `FR-006`)*
2. **Given** a default scope, **When** exclusive relays `wss://one.example` and `wss://two.example` are set and relay work is disabled, **Then** relay work is disabled, router discovery is disabled, read admission is `wss://one.example` and `wss://two.example`, and it has no delivery path. *(Maps to `FR-004`, `FR-005`, `FR-006`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Default scope)**: `Scope::default()` MUST start with no session, relay work enabled (`uses_relays() == true`), empty `on_relays`, no `exclusive_relays` (unrestricted read admission), router discovery enabled (`uses_routers() == true`), and a valid delivery path (`has_delivery_path() == true`).
  - Verbatim quotes:
    > "huh? I dont undetstand; there should be no \"app-wide\" relay defaults; that's the job of routers, particularly of app router that always returns the configured relays as the router to be used"
    *(2026-11-02 19:13 UTC, `digdig` `48994/transcript^550`, `e36bbda3-6238-472d-bd71-66d4fcfde555.jsonl` L585)*

- **FR-002 (Session carries a signer directly or a read-only public key)**: `Session` MUST represent either `Session::Signer(Arc<dyn Signer>)` (exposing its public key and signer directly without any lookup registry) or `Session::ReadOnly(PublicKey)` (exposing its public key and returning `None` from `signer()`), and `Scope::with_session` MUST accept either via `Into<Session>`.
  - Verbatim quotes:
    > "scopes are told \"use this signer\", so there's no \"lookup\" and \"waits if that signer is missing or unavailable\" only makes sense for when a signer is a remote signer that can't sign, but the remote signer CAN receive a .sign() order, but it can't fulfill it until the remote signer comes online, but that's something the remote signer should own anyway"
    *(2026-10-28 11:01 UTC, Claude archive `9e90f901-5bdb-40c9-88b9-ba955dd78388.jsonl` L10)*
    > "I want to add read-only support so I can do something like use a scope from the point of view of some npub"
    *(2026-11-02 08:37 UTC, Claude archive `58f13296-a5d0-471a-b537-0b93a8c45981.jsonl` L10)*
    > "I really dislike \"accounts\""
    > "Session, yeah, sue."
    *(2026-11-02 12:40 & 19:13 UTC, `digdig` `48994/transcript^511`, `^550`, `e36bbda3-6238-472d-bd71-66d4fcfde555.jsonl` L544, L585)*

- **FR-003 (Additive explicit relays as plain `RelayUrl` collections)**: `Scope::with_on_relays` MUST accept a fixed collection of plain `RelayUrl` values, expose them through `on_relays()` and `work_relays()`, keep `uses_routers() == true` when no exclusive set is present, and leave read admission unrestricted (`exclusive_relays() == None`).
  - Verbatim quotes:
    > "nip29 shouldn't have a RelayScope -- we had already concluded that RelayScope was basically just an array so a simple array should be used -- didn't we agree on that?"
    *(2026-08-17 18:50 UTC, `digdig` `9449/transcript^10`, workspace `nmp`)*
    > "relays should just be relay urls always, not relays"
    *(2026-09-17 09:45 UTC, `digdig` `1049/transcript^678`)*
    > "to avoid the relays bool vs array let's just name the array of relays \"on_relays\" or something like that"
    *(2026-09-17 10:27 UTC, `digdig` `1049/transcript^930`)*
    > "Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means \"no routing\". So on_relays means \"do the thing on these relays + whatever the routers say\" and exclusive_relays means \"do the thing on these relays and don't even query the routers\"."
    *(2026-10-07 08:30 UTC, `digdig` `5/transcript^4044`)*

- **FR-004 (Exclusive relays suppress routers, clear `on_relays`, and define work and read admission)**: `Scope::with_exclusive_relays` MUST set the complete relay set for both `work_relays()` and read admission (`exclusive_relays()`), suppress router discovery (`uses_routers() == false`) without rejecting the combination, and clear `on_relays`.
  - Verbatim quotes:
    > "exclusive_relays on its own is valid: i.e. scoped({ exclusive_relays:[relay1], relays:[relay1] }) is equivalent to scoped({ exclusive_relays:[relay1]}) --- i.e. the user doesn't need to specify both \"only from these relays\" and also \"demand a req on this relay\""
    *(2026-09-17 10:27 UTC, `digdig` `1049/transcript^930`)*
    > "Exclusive relays win; remove the rejection (Recommended)"
    *(2026-10-07 08:30 UTC, `digdig` `5/transcript^4051`)*
    > "yes, exclusive_relays should clear on_relays, the \"only ask relays A, B, C but also accept events from relays A, B, C, D\" is YAGNI, we can drop that support"
    *(2026-10-28 10:22 UTC, Claude archive `db811207-3f40-4f03-ae87-698c2e5b1d16.jsonl` L646)*

- **FR-005 (Disabling relay work via `with_use_relays(false)`)**: `Scope::with_use_relays(false)` MUST disable relay work (`uses_relays() == false`) and router discovery (`uses_routers() == false`) without inventing a policy wrapper type, while preserving any `exclusive_relays` read-admission filter for passive observation.
  - Verbatim quotes:
    > "FavaHandle should not have a \"NetworkPolicy\" that's complete fucking bullshit; the scope is \"use relays for this or not\", there is no made up \"network policy\".... ffs!"
    *(2026-09-15 10:54 UTC, `digdig` `1190/transcript^108`)*
    > "fava.scoped({ sources: { exclusive_relays: [relay1, relay2], relays: false, cache: false } }.subscribe(....) -> receive events without creating any REQ demands on any relay, without loading anything from the cache, exclusively from events coming from relay1 or relay2"
    *(2026-09-17 10:09 UTC, `digdig` `1049/transcript^792`)*

- **FR-006 (Delivery-path projection rejects undeliverable publications)**: `Scope::has_delivery_path()` MUST return `true` when `uses_relays()` is `true` and either `work_relays()` is non-empty or `uses_routers()` is `true`, and MUST return `false` when `uses_relays()` is `false` or when an empty `exclusive_relays` set suppresses routers and leaves zero destinations.
  - Verbatim quotes:
    > "publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere -- there is \"local-only\" publication"
    *(2026-09-18 14:10 UTC, `digdig` `1193/transcript^1827`)*

- **FR-007 (Immutable fixed-value composition with Rust-idiomatic getters and `with_*` setters)**: `Scope` MUST carry fixed relay sets (never live/reactive values), compose immutably by value through Rust-idiomatic `with_*` setters (leaving cloned base scopes untouched), and expose Rust-idiomatic getters without `get_` prefixes.
  - Verbatim quotes:
    > "I want the simple version; whatever is the simplest, no live relays can be specified, do you fucking understand?"
    *(2026-09-17 15:06 UTC, `digdig` `1193/transcript^360`)*
    > "add getters, clean the repl"
    > "yes, switch interfaces to whatever is rust-idiomatic"
    *(2026-10-28 10:22 & 10:33 UTC, Claude archive `db811207-3f40-4f03-ae87-698c2e5b1d16.jsonl` L646, L763)*

### Key Entities

- **`Session`**: `enum Session { Signer(Arc<dyn Signer>), ReadOnly(PublicKey) }`. Implements `Clone`, `PartialEq`, `Eq`, `Debug`, `From<PublicKey>`, `From<Arc<S: Signer + 'static>>`, and `From<Arc<dyn Signer>>`. Exposes `public_key()` and `signer()`.
- **`Scope`**: Immutable resolved operation context (`Default`, `Clone`, `PartialEq`, `Eq`, `Debug`) carrying `session: Option<Session>`, `relays: bool`, `on_relays: BTreeSet<RelayUrl>`, and `exclusive_relays: Option<BTreeSet<RelayUrl>>`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-scope` or encoded in its BDD suite:

- **App-wide relay configuration / defaults (`Fava::apply`, `Fava::defaults`, `Scope::root`, `Scoped` handles, partial `Setting<T>` merging)**: Explicitly removed on 2026-11-02 (`48994/transcript^465`, `^550`: *"there should be no 'app-wide' relay defaults; that's the job of routers"*).
- **Session persistence, login state, or signer/account registry (`fava-accounts`)**: Rejected on 2026-10-28 (`9e90f901` L10: *"scopes are told 'use this signer', so there's no 'lookup'"*) and 2026-11-02 (`48994/transcript^511`: *"I really dislike 'accounts'"*). Current logged-in session lives in `fava`.
- **`skip_cache()` / `cache: bool` on `Scope`**: Removed from `Scope` on 2026-10-17 (`01a14395`); Pablo's 2026-11-02 `skip_cache()` (`48994/transcript^550`) lives on `fava`'s `SubscribeBuilder` and `LiveQuery`, not on `fava-scope::Scope`.
- **Chained app-facing builders (`on_relays`, `only_on_relays`, `use_relays`, `with_session`, `skip_cache`) and nested-query inheritance**: Owned by `fava`, which resolves them into `fava_scope::Scope` at `.start()` / `.get()`.
- **Live / reactive relay sets (`Live<Scope>`, `Live<BTreeSet<RelayUrl>>`)**: Explicitly rejected on 2026-09-17 (`1193/transcript^360`: *"no live relays can be specified"*).
- **Separate read/write relay types (`ReadRelay`, `WriteRelays`) and policy wrapper types (`NetworkPolicy`, `VisibilityPolicy`, `RelayScope`)**: Explicitly rejected (`9449/transcript^10`, `1190/transcript^108`, `1048/transcript^7`, `1193/transcript^503`).
- **`routing: bool` parameter and exclusive+routing conflict errors**: Replaced on 2026-10-07 (`5/transcript^4044`, `^4051`) by `exclusive_relays` suppressing routers without error.
- **Mixed read-admission union (`on_relays ∪ exclusive_relays`)**: Explicitly dropped as YAGNI on 2026-10-28 (`db811207` L646).
- **Recent relay checks / staleness (`LastChecked`, `accepted_staleness`)**: Kept off `Scope` on 2026-09-12 (`794/transcript^9785`) and 2026-10-28 (`e04fdd86`).

---

## Underdefined / Ambiguous Edges & Flagged Gaps *(Not in BDD)*

The following behaviors currently exist in `crates/fava-scope/src/lib.rs` (covered by unit tests or internal conventions, **not** by BDD) and warrant review:

1. **`Session::PartialEq` uses `Arc::ptr_eq` for `Session::Signer` (`crates/fava-scope/src/lib.rs` L41–L49, `docs/specs/scope.md` A26/A27)**:
   - *Current code*: `(Self::Signer(left), Self::Signer(right)) => Arc::ptr_eq(left, right)`, while `Self::ReadOnly` compares `PublicKey` by value, and `Signer` never equals `ReadOnly`. Two separately constructed `Arc<dyn Signer>` instances for the same key compare unequal (`!=`), even when they represent the same identity.
   - *Provenance*: Agent decision in `docs/specs/scope.md` A26/A27; Pablo never specified pointer-identity equality for `Session::Signer`.
   - *Open question for Pablo*: Should two `Session::Signer` values compare by `Arc::ptr_eq` (exact signer object identity) or by `PublicKey` (or should `Session` drop `PartialEq` altogether if nothing needs signer equality)?
2. **Calling `with_on_relays` after `with_exclusive_relays` directly on `Scope` (`crates/fava-scope/src/lib.rs` L143–L157, `docs/specs/scope.md` A22)**:
   - *Current code*: `with_exclusive_relays` clears `on_relays`, so `on_relays -> exclusive_relays` yields an empty `on_relays()`. However, `with_exclusive_relays([a]).with_on_relays([b])` retains `on_relays() == {b}` while `exclusive_relays() == Some({a})`, `work_relays() == {a}`, and `uses_routers() == false`. (`fava`'s builders avoid this by only invoking one of the two methods during resolution.)
   - *Provenance*: Agent decision in A22 (*"last write wins per setting, and `on_relays` does not clear the exclusive set, which the user did not ask for"*).
3. **Reads with an empty `exclusive_relays` set (`docs/EXPLICIT_REQUIREMENTS.md` L3071–L3073, `docs/specs/scope.md` A17)**:
   - *Current code*: `Scope::default().with_exclusive_relays([])` is a valid `Scope` with `work_relays()` empty, `uses_routers() == false`, `exclusive_relays() == Some({})`, and `has_delivery_path() == false`.
   - *Provenance*: Pablo explicitly made empty-target publish an error on 2026-09-18 (`1193/transcript^1827`), while empty-exclusive read semantics remained unsettled (`docs/EXPLICIT_REQUIREMENTS.md` L3073).
4. **Stale crate description in `crates/fava-scope/Cargo.toml`**:
   - *Current metadata*: `description = "Immutable operation policy composition for fava2"` reflects the pre-2026-11-02 partial-`Scope` era (`Scope::apply` layering). Today `fava-scope` holds the resolved `Scope` and `Session` values while `fava` owns chained operation-builder composition and `skip_cache`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-007`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-scope/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode agent-invented requirements (`Arc::ptr_eq` equality, internal call-order quirks) or out-of-crate responsibilities (`skip_cache`, app-wide defaults, login/account registry, refusal errors).
- **SC-003**: `fava-scope` retains dependencies only on `fava-primitives` and `fava-signer` (plus optional `uniffi`/`fava-uniffi`) and owns no runtime, registry, or cache state.
- **SC-004**: `cargo test -p fava-scope --test bdd`, `rustfmt --edition 2024 --check crates/fava-scope/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-scope --test bdd -- -D warnings` pass cleanly.
