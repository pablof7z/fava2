# Research: Per-Relay NIP-29 Group State Reads with Event Identity and Lifecycle Visibility

**Feature**: `022-simple-groups-state-reads`  
**Date**: 2026-12-06  
**Spec**: [spec.md](spec.md)

This document consolidates Phase 0 codebase research across `fava-simple-groups`, `fava`, `fava-subscriptions`, `fava-relay`, `fava-uniffi`, `fava-primitives`, `fava-cli`, `fava-repl`, `examples/fava-groups`, and `fixtures/swift-fava`. Every technical unknown is resolved against current repository source at `master`.

---

## 1. `fava-simple-groups` Rust Snapshot Types and Ordering

### Decision

- Add `pub event_id: EventId` and `pub relay_pubkey: PublicKey` to `SimpleGroupMetadata` while keeping its derived `Clone, Debug, PartialEq, Eq, PartialOrd, Ord`.
- Introduce `SimpleGroupAdmins` (`event_id: EventId`, `relay_pubkey: PublicKey`, `admins: Vec<SimpleGroupAdmin>`) and `SimpleGroupMembers` (`event_id: EventId`, `relay_pubkey: PublicKey`, `members: Vec<PublicKey>`), both deriving `Clone, Debug, PartialEq, Eq, PartialOrd, Ord` and exposing `pub fn from_event(event: &Event) -> Option<Self>`.
- Align all three handle reads on the same per-relay lazy return shape:
  - `SimpleGroup::metadata(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMetadata>)>`
  - `SimpleGroup::admins(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupAdmins>)>`
  - `SimpleGroup::members(&self, fava: &Fava) -> Vec<(RelayUrl, LatestQuery<SimpleGroupMembers>)>`
- Keep `SimpleGroup::metadata_query(&self, fava: &Fava) -> SortedQuery<SimpleGroupMetadata>` (`pub(crate)`) for `SimpleGroupQueries::with_metadata`, keep `SimpleGroup::edit_metadata(&self, current: Option<&SimpleGroupMetadata>)` unchanged, and keep `simple_groups_on(fava: &Fava, relay: RelayUrl) -> LiveQuery<(PublicKey, SimpleGroupMetadata)>` functional with the updated `SimpleGroupMetadata`.

### Rationale

- **Ordering compatibility (`Ord`/`PartialOrd`)**: Verified in `crates/fava-primitives/src/hex.rs` that both `EventId` and `PublicKey` derive `Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash`. Adding `event_id` and `relay_pubkey` to `SimpleGroupMetadata` preserves `#[derive(PartialOrd, Ord)]` with zero custom comparison code. `SimpleGroupQueries::with_metadata` (`crates/fava-simple-groups/src/composition.rs`) binds each `(PublicKey, SimpleGroup)` row to `group.metadata_query(&fava)` (`SortedQuery<SimpleGroupMetadata>` ordered by `By::Newest`) via `bind_first`, so each `(person, group)` row holds at most one metadata snapshot in its `BTreeSet`.
- **Lenient decoding & `d`-tag gate**: `SimpleGroupMetadata::from_event` (`crates/fava-simple-groups/src/metadata.rs`) validates `event.kind == KIND_SIMPLE_GROUP_METADATA` and a non-empty `d` tag (`event.tags.iter().filter(|t| t.kind() == "d").find_map(Tag::content).filter(|id| !id.is_empty())`). Previously, private `admins()` and `members()` helpers in `crates/fava-simple-groups/src/reads.rs` did not check `event.kind` or a non-empty `d` tag because they were only invoked inside filtered queries. Promoting them to public `SimpleGroupAdmins::from_event` and `SimpleGroupMembers::from_event` adds the matching `kind` (`39001` / `39002`) and non-empty `d`-tag gate while keeping lenient `p`-tag decoding (skipping malformed `p` rows, stripping empty `""` role cells in kind `39001`, preserving non-empty role order, and returning `Some` with an empty entry list when zero valid `p` rows exist).
- **`edit_metadata` unaffected**: `SimpleGroupMetadataEdit::new` (`crates/fava-simple-groups/src/metadata.rs`) clones `current.tags`, removes `d` tags, and ensures the group's `h` tag. Adding `event_id` and `relay_pubkey` to `SimpleGroupMetadata` requires no changes to `SimpleGroupMetadataEdit`.
- **Single-newest-event semantics via `fava::LatestQuery<T>`**: Verified in `crates/fava/src/latest_query.rs` that `LatestQuery<T>` is `#[must_use]` and completely lazy until `.start()`, tracks the single newest admitted mappable event by `(created_at, id)` using a `BTreeMap<(Timestamp, EventId), Arc<Event>>`, falls back to the next-newest remaining event on deletion and to `None` when none remain, and exposes `.skip_cache()`, `.close_on_eose()`, `.with_session(...)`, `.use_relays(...)`, `.accepted_staleness(...)`, `.without_accepted_staleness()`, `.groupable(...)`, plus `LatestSubscription::{live, requests, backfill, close, stop}`.
- **Naming compliance**: All public types follow `SimpleGroup*` (`SimpleGroupMetadata`, `SimpleGroupAdmins`, `SimpleGroupMembers`, `SimpleGroupAdmin`), with zero use of `"Evidence"`.

### Alternatives Considered

- **Changing `simple_groups_on` return type from `LiveQuery<(PublicKey, SimpleGroupMetadata)>` to `LiveQuery<SimpleGroupMetadata>`**: Rejected as out of scope. FR-002 scopes the clean break to `SimpleGroup::{metadata, admins, members}`, and FR-012 specifies keeping `simple_groups_on` functional with the updated metadata snapshot. Keeping the existing tuple preserves `fava-repl`'s `hosted_groups_card` and `connect.fava` showcase without unrelated churn while `metadata.event_id` and `metadata.relay_pubkey` are available on every discovered snapshot.
- **Adding `id: String` to `SimpleGroupAdmins` and `SimpleGroupMembers`**: Rejected to avoid speculative surface beyond `spec.md` Key Entities and FR-005/FR-007. Both types already require a non-empty `d` tag during `from_event` decoding and are read from a `SimpleGroup` handle that already carries `group.id()`.
- **Custom NIP-29 state enum or wrapper around `LatestSubscription`**: Rejected under Constitution Principles II and IV. `fava` and `fava-subscriptions` already own subscription lifecycle, `Backfill`, and `RelayRequest`; `fava-simple-groups` composes `LatestQuery<T>` directly without wrapping or duplicating lifecycle state.

---

## 2. Subscription Lifecycle & Relay Progress Semantics (One-Shot vs. Ongoing Live)

### Decision

Reuse `fava::LatestSubscription<T>`'s existing native signals unchanged across both Rust and Swift/UniFFI:
- **Snapshot**: `sub.live()` -> `Live<Option<T>>` (`None` = absent or not yet received; `Some(T)` with empty `admins`/`members` = present empty state event; `Some(T)` with entries = populated state).
- **One-shot completion (`close_on_eose`)**: `sub.backfill()` -> `Live<Backfill>` (`Pending` -> `Complete` after the relay's `EOSE` is processed and all preceding events are settled; `NoRelays` if `use_relays(false)`).
- **Per-relay request & connection visibility**: `sub.requests()` -> `Live<Arc<[RelayRequest]>>`, where each `RelayRequest` carries:
  - `progress: Live<ReqProgress>` (`ReqProgress { state: ReqState::{Pending, Active, Closed(String)}, eose: bool }`)
  - `relay: Relay` (`relay.url()`, `relay.connection() -> Live<Connection>`, `relay.connect_error() -> Live<Option<TransportError>>`).

### Rationale

Verified directly in `crates/fava-subscriptions/src/lib.rs` and `crates/fava-relay/src/relay.rs`:
- **Synchronous initial population**: `FavaSubscriptions::subscribe_with` runs `refresh(...)` synchronously before returning `RelayRequests`. Therefore, for a per-relay read (`only_on_relays([relay])` with `use_relays(true)`), `sub.requests().snapshot()` immediately contains the relay's `RelayRequest` on return from `.start()`.
- **Fail-closed behavior on `CLOSED` in `close_on_eose` mode**: `Requests::finish` in `crates/fava-subscriptions/src/lib.rs` only marks a relay complete when `on_eose` fires and `progress.eose == true`. When a relay sends `CLOSED <reason>`, the `RelayRequest` stays in `requests()`, `backfill()` stays `Backfill::Pending` (never falsely reporting `Complete`), and `req.progress()` transitions to `ReqProgress { state: ReqState::Closed(reason), eose: false }`.
- **Fail-closed behavior on connection failure**: When a relay fails to connect, `backfill()` stays `Backfill::Pending`, `req.progress()` stays `{ state: Pending, eose: false }`, `req.relay.connection()` moves `Connecting -> Retrying`, and `req.relay.connect_error()` exposes `Some(TransportError)`.
- **Ongoing live mode across reconnects**: Without `close_on_eose()`, the `RelayRequest` remains in `requests()` for the subscription's lifetime. On transport drop, `relay.connection()` transitions to `Connecting`/`Retrying`, `req.progress()` resets to `{ state: Pending, eose: false }` until the rewritten `REQ` receives `EOSE` again, while `sub.live()` retains the last-received snapshot for callers to label as last known.
- **Confirmed absent vs. present empty**: When `backfill() == Complete` (one-shot) or `req.progress() == { Active, eose: true }` (ongoing live), `live() == None` unambiguously means confirmed absent, whereas `live() == Some(snapshot)` with empty `admins`/`members` unambiguously means present empty state with `event_id` and `relay_pubkey`.

### Alternatives Considered

- **Exposing a unified `Relay` lookup on `Fava` in UniFFI instead of through `RelayRequest::relay()`**: Rejected. `RelayRequest::relay()` returns the exact `Relay` socket handling that subscription's `REQ` (including per-account NIP-42 sockets selected by `FavaRelayPools::relay(url, account)`), whereas a pool lookup by URL could observe a different socket.

---

## 3. Shared UniFFI & Swift Ownership Architecture

### Decision

Project each concern inside its own owning crate behind its `uniffi` Cargo feature, following `docs/specs/swift-bindings.md` A1–A2 and Constitution Principles II and III:

1. **`fava-uniffi`** (`crates/fava-uniffi/src/lib.rs`):
   - Add a `clone` arm to `fava_uniffi::live!`: `live!(vis Name, clone T)` for `Clone` UniFFI records/enums that cross by value (`(*live.snapshot()).clone()`), complementing existing `copy T`, `Option<T>`, and `T` arms.
2. **`fava-relay`** (`crates/fava-relay/`):
   - Expand existing `uniffi` feature (`Cargo.toml`, `BUILD.bazel`, `src/lib.rs`, `src/relay.rs`, `src/transport.rs`, `src/uniffi.rs`) and add `uniffi.toml` (`omit_argument_labels = true`) and `swift/LiveRelay.swift`.
   - Derive UniFFI traits directly on the owned Rust types:
     - `Connection` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]`)
     - `ReqState` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]`)
     - `ReqProgress` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Record))]`)
     - `TransportError` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`, exporting `description() -> String`, matching `ParseError` and `StoreFailure` per `swift-bindings.md` A8)
     - `Relay` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`, exporting `url() -> RelayUrl`, `connection() -> Arc<LiveConnection>`, `connectError() -> Arc<LiveConnectError>`)
   - Make `#[cfg(feature = "uniffi")] pub mod uniffi;` public only for the shared live wrappers another crate's projection must name (`LiveConnection`, `LiveConnectError`, `LiveReqProgress`), matching `crates/fava/src/uniffi.rs` (`swift-bindings.md` A19).
   - `swift/LiveRelay.swift`: `LiveSource` conformances for `LiveConnection`, `LiveConnectError`, `LiveReqProgress`.
3. **`fava-subscriptions`** (`crates/fava-subscriptions/`):
   - Add `uniffi` Cargo feature (`Cargo.toml`, `BUILD.bazel`, `src/lib.rs`, `src/uniffi.rs`), `uniffi.toml` (`omit_argument_labels = true`), and `swift/LiveRelayRequests.swift`.
   - Derive UniFFI traits directly on the owned Rust types:
     - `Backfill` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Enum))]`)
     - `RelayRequest` (`#[cfg_attr(feature = "uniffi", derive(::uniffi::Object))]`, exporting `relay() -> Arc<Relay>` and `progress() -> Arc<LiveReqProgress>`)
   - Export `pub LiveBackfill` (via `fava_uniffi::live!(pub LiveBackfill, copy Backfill)`) and `pub LiveRelayRequests` (wrapping `Live<Arc<[RelayRequest]>>`, returning `Vec<Arc<RelayRequest>>` from `snapshot()` and pushing wakes via `fava_uniffi::listen`).
   - `swift/LiveRelayRequests.swift`: `LiveSource` conformances for `LiveBackfill` and `LiveRelayRequests`.
4. **`fava`** (`crates/fava/Cargo.toml`, `crates/fava/src/uniffi.rs`):
   - Enable `"fava-relay/uniffi"` and `"fava-subscriptions/uniffi"` under `fava`'s `uniffi` feature, and re-export `pub use fava_subscriptions::uniffi::{LiveBackfill, LiveRelayRequests};` from `fava::uniffi` (mirroring `pub use fava_subscriptions::{Backfill, RelayRequest};` in `crates/fava/src/lib.rs`).
5. **`fava-simple-groups`** (`crates/fava-simple-groups/`):
   - Derive UniFFI traits on the owned Rust types:
     - `SimpleGroupMetadata` (`uniffi::Object`), exporting all decoded fields (`eventId`, `relayPubkey`, `id`, `name`, `picture`, `banner`, `about`, `isPrivate`, `isRestricted`, `isHidden`, `isClosed`, `isLivekit`, `supportedKinds`, `parent`, `children`, `tags`) plus `fromEvent`.
     - `SimpleGroupAdmin` (`uniffi::Record` with `pubkey: PublicKey`, `roles: Vec<String>`).
     - `SimpleGroupAdmins` (`uniffi::Object`), exporting `eventId`, `relayPubkey`, `admins`, plus `fromEvent`.
     - `SimpleGroupMembers` (`uniffi::Object`), exporting `eventId`, `relayPubkey`, `members`, plus `fromEvent`.
   - On `SimpleGroup`: add `relays() -> Vec<RelayUrl>` and update `metadata`, `admins`, `members` to return per-relay lazy query objects carrying their `relay` URL:
     - `SimpleGroup.metadata(_ fava: Fava) -> [SimpleGroupMetadataQuery]`
     - `SimpleGroup.admins(_ fava: Fava) -> [SimpleGroupAdminsQuery]`
     - `SimpleGroup.members(_ fava: Fava) -> [SimpleGroupMembersQuery]`
   - Each `SimpleGroup*Query` object holds `(relay: RelayUrl, query: LatestQuery<T>)` and projects:
     - `relay() -> RelayUrl`
     - `skipCache()`, `closeOnEose()`, `useRelays(_:)`, `withSession(_:)`, `acceptedStaleness(_:)`, `withoutAcceptedStaleness()`, `groupable(_:)` (each returning a cloned copy `Arc<Self>`)
     - `start() -> SimpleGroup*Subscription`
   - Each `SimpleGroup*Subscription` object holds `(relay: RelayUrl, subscription: LatestSubscription<T>)` and projects:
     - `relay() -> RelayUrl`
     - `live() -> LiveSimpleGroup*` (conforming to `LiveSource`)
     - `requests() -> LiveRelayRequests` (from `fava-subscriptions`, conforming to `LiveSource`)
     - `backfill() -> LiveBackfill` (from `fava-subscriptions`, conforming to `LiveSource`)
     - `close()`, `stop()`
   - Replace `crates/fava-simple-groups/swift/LiveSimpleGroupMetadata.swift` with `crates/fava-simple-groups/swift/LiveSimpleGroupState.swift` declaring `LiveSource` conformances for `LiveSimpleGroupMetadata`, `LiveSimpleGroupAdmins`, and `LiveSimpleGroupMembers`.

### Rationale

- **Zero duplicated lifecycle/relay projections**: `fava-relay` owns `Relay`, `Connection`, `ReqState`, `ReqProgress`, `TransportError`; `fava-subscriptions` owns `Backfill` and `RelayRequest`. Any future projected crate (`fava-profile`, `fava-blossom`, or `fava::Subscription`) can return `LiveBackfill` and `LiveRelayRequests` without re-projecting relay or subscription state.
- **Zero extra Cargo dependencies for consumers or `fava-simple-groups`**: Verified in `crates/fava-cli/src/swift.rs` that `fava-cli swift` discovers UniFFI modules directly from the compiled staticlib metadata and automatically copies each linked crate's `swift/*.swift` directory and applies its `uniffi.toml` via `[crate-roots]`. Because `fava/uniffi` enables `fava-subscriptions/uniffi` and `fava-relay/uniffi`, consumer native crates (like `examples/fava-groups/crates/fava-groups-native` and `infra-monitor`) do not need to add new dependencies.
- **Globally unique Swift filenames**: `fava-cli swift` enforces unique basenames across all linked crates' `swift/` directories (`crates/fava-cli/src/swift.rs:341`). Verified that `LiveRelay.swift`, `LiveRelayRequests.swift`, and `LiveSimpleGroupState.swift` do not collide with any existing Swift file (`Live.swift`, `LiveSources.swift`, `HeldProperty.swift`, `LiveProperty.swift`, `FeedRows.swift`, `FavaBlossom.swift`, `FavaFollows.swift`, `FavaProfile.swift`, `LiveProfile.swift`).
- **Why `SimpleGroup*Query` carries `relay()` directly instead of a separate `{ relay, query }` record**: Rust uses the 2-tuple `(RelayUrl, LatestQuery<T>)` because tuples and generics are built in. UniFFI lacks both tuples and generics, so each state kind already needs a concrete query class (`SimpleGroupMetadataQuery`, etc.). Carrying `relay()` on the query and subscription avoids 3 redundant wrapper records while keeping `relay()` accurate (omitting `onRelays`/`onlyOnRelays` overrides on the per-relay Swift query ensures `relay()` never disagrees with the targeted relay).
- **Why `LiveRelayRequests` is a hand-declared live object in `fava-subscriptions` rather than a list arm in `fava_uniffi::live!`**: Preserves `swift-bindings.md` A5's restriction against adding a generic list arm to `live!` (which prevents accidental full-array copying of large event feeds). `requests()` holds only the small set of active relay sockets for one subscription (1 for a per-relay group state read) and wakes only when the active relay set changes, not on every progress or connection transition.
- **Push-only observation, zero polling**: Every live value (`LiveSimpleGroup*`, `LiveBackfill`, `LiveRelayRequests`, `LiveReqProgress`, `LiveConnection`, `LiveConnectError`) pushes wakes through `fava_uniffi::listen` -> `LiveListener` -> `Observed<Source>` on the main actor.
- **Swift keyword safety**: `SimpleGroupMetadata`'s five boolean flags project as `isPrivate()`, `isRestricted()`, `isHidden()`, `isClosed()`, and `isLivekit()`, avoiding Swift's reserved `private` keyword cleanly and following Swift API Design Guidelines for boolean getters.
- **Lifetime preservation for `@Live`**: `group.metadata(fava)[0].start().live()` works directly inside `@Live(source) { fava in ... }` because `LatestSubscription::live()` retains `keep_alive(Arc::clone(&subscription))` inside `Live<Option<T>>` (`crates/fava/src/latest_query.rs:170`), so dropping the temporary `SimpleGroupMetadataSubscription` keeps the read alive until `Observed` drops.

### Alternatives Considered

- **Projecting `Relay`/`Backfill`/`ReqProgress` inside `fava/src/uniffi.rs` or `fava-simple-groups/src/uniffi.rs`**: Rejected. Violates Constitution Principle II ("One Owner per Concern") and `swift-bindings.md` A1 (using `#[uniffi::remote]` copies definitions across crates and drifts; deriving directly on the type in its owning crate is the single declaration).
- **Exporting a public `latest!` macro from `fava`**: Rejected under YAGNI (Constitution Principle IV). Only `fava-simple-groups` currently projects lazy `LatestQuery<T>`/`LatestSubscription<T>` to Swift (3 instantiations); a private macro inside `crates/fava-simple-groups/src/uniffi.rs` avoids expanding `fava`'s public Rust surface until a second crate needs it.
- **Adding a separate `SimpleGroup*RelayQuery { relay, query }` record around `SimpleGroup*Query`**: Rejected in favor of carrying `relay()` on `SimpleGroup*Query` and `SimpleGroup*Subscription` (3 fewer exported Swift types, cleaner call sites like `group.metadata(fava)[0].start().live()`, and `relay()` stays accessible after `.start()`).

---

## 4. In-Repository Callers, Examples, Tests, and Documentation Impact

Complete repository grep confirmed every affected caller and document:

| Area | File(s) | Required Update |
|---|---|---|
| `fava-simple-groups` core | `src/lib.rs`, `src/metadata.rs`, `src/reads.rs`, `src/uniffi.rs`, `swift/` | Add `event_id`/`relay_pubkey` to `SimpleGroupMetadata`; add `SimpleGroupAdmins` & `SimpleGroupMembers` with `from_event`; change `metadata`, `admins`, `members` to `Vec<(RelayUrl, LatestQuery<T>)>`; update UniFFI projection & `swift/LiveSimpleGroupState.swift` (deleting `LiveSimpleGroupMetadata.swift`). |
| `fava-simple-groups` tests & docs | `src/tests/reads.rs`, `tests/bdd.rs`, `tests/features/state_and_content.feature`, `README.md` | Update existing metadata/admin/member assertions for per-relay `LatestQuery` and `event_id`/`relay_pubkey`; add tests for absent vs. present empty vs. populated vs. `CLOSED`/connect-error in both one-shot (`skip_cache` + `close_on_eose` + `backfill`) and ongoing live modes, multi-signer single-newest replacement + deletion fallback, and UniFFI projection unit tests (under `--//:uniffi`). |
| `fava-uniffi` | `src/lib.rs` | Add `clone` arm to `live!` macro. |
| `fava-relay` | `src/lib.rs`, `src/relay.rs`, `src/transport.rs`, `src/uniffi.rs`, `uniffi.toml`, `swift/LiveRelay.swift` | Project `Relay`, `Connection`, `ReqState`, `ReqProgress`, `TransportError`, `LiveConnection`, `LiveConnectError`, `LiveReqProgress`. |
| `fava-subscriptions` | `Cargo.toml`, `BUILD.bazel`, `src/lib.rs`, `src/uniffi.rs`, `uniffi.toml`, `swift/LiveRelayRequests.swift` | Add `uniffi` feature; project `Backfill`, `RelayRequest`, `LiveBackfill`, `LiveRelayRequests`. |
| `fava` | `Cargo.toml`, `src/uniffi.rs` | Enable `fava-relay/uniffi` and `fava-subscriptions/uniffi` in `fava`'s `uniffi` feature; re-export `LiveBackfill` and `LiveRelayRequests` in `fava::uniffi`. |
| `fava-repl` | `examples/fava-repl/modules/fava_simple_groups/{mod.rs,queries.rs,replay.rs,README.md}`, `examples/fava-repl/showcase/simple-groups-content/simple-groups-content.fava`, `examples/fava-repl/tests/simple-groups-chat.py` | Update `SimpleGroup::metadata`, `admins`, `members` bindings to return `[{ relay, query: LatestQuery }]`; add `event_id`/`relay_pubkey` to `SimpleGroupMetadata` rendering; bind `SimpleGroupAdmins::from_event` and `SimpleGroupMembers::from_event` and snapshot rendering; update replay, showcase script, chat E2E test, and module README. |
| `examples/fava-groups` | `examples/fava-groups/ios/Sources/GroupScreen.swift` | Update `_metadata = Live(source) { fava in group.metadata(fava)[0].start().live() }` (zero references to removed group-wide `metadata`). |
| `fixtures/swift-fava` | `Cargo.toml`, `BUILD.bazel`, `src/lib.rs`, `Tests/SwiftFavaTests/SimpleGroupStateTests.swift` | Add `fava-simple-groups` (`uniffi`) to `swift-fava-native` and add Swift XCTest coverage for all three per-relay state reads (`metadata`, `admins`, `members`) and reactive lifecycle/progress visibility (populated, present empty, confirmed absent, `CLOSED` refusal, disconnect/reconnect, one-shot `skipCache` + `closeOnEose` + `backfill` + `stop`) with zero polling. |
| Product specs | `docs/specs/protocols.md`, `docs/specs/swift-bindings.md` | Reconcile `fava-simple-groups` A9/A10/A17/Design and `swift-bindings.md` with per-relay snapshot reads, `SimpleGroupAdmins`/`SimpleGroupMembers`, `event_id`/`relay_pubkey`, and `fava-relay`/`fava-subscriptions`/`fava-simple-groups` UniFFI projections. |

---

## 5. Build and Verification Toolchain

Verified directly in `BUILD.bazel`, `tools/bazelw`, `crates/fava-cli/BUILD.bazel`, `fixtures/swift-fava/README.md`, and `examples/fava-groups/README.md`:

- **Rust workspace**: Rust edition `2024`, `rust-version = "1.99"`, Bazel wrapper `tools/bazelw` (primary repo build/test workflow per `swift-bindings.md`), Cargo for `fava-cli swift` consumer packaging.
- **Core Rust unit, doc, and BDD tests**:
  - `tools/bazelw test //crates/fava-simple-groups:all //crates/fava-relay:all //crates/fava-subscriptions:all //crates/fava:all //crates/fava-uniffi:all`
- **UniFFI-enabled Rust tests & Swift binding visibility verification**:
  - `tools/bazelw test --//:uniffi //crates/fava-simple-groups:tests //crates/fava-relay:tests //crates/fava-subscriptions:tests //crates/fava:tests //crates/fava-uniffi:tests //crates/fava-cli:swift_visibility`
- **`fava-repl` tests & showcase scripts**:
  - `tools/bazelw test //examples/fava-repl:tests //examples/fava-repl:fava_simple_groups_scripts //examples/fava-repl:simple_groups_chat_terminal`
- **macOS Swift package build & XCTest (`fixtures/swift-fava`)**:
  - `tools/bazelw build //:local-relay`
  - `tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/fixtures/swift-fava" --out "$PWD/fixtures/swift-fava/build" --target aarch64-apple-darwin`
  - `relay_bin="$(tools/bazelw cquery --output=files //:local-relay)"`
  - `python3 fixtures/e2e-support/live/run-supervised.py --relay-bin "$PWD/$relay_bin" -- env FAVA_RELAY_URL={relay} swift test --package-path fixtures/swift-fava`
- **iOS showcase package build (`examples/fava-groups`)**:
  - `tools/bazelw run //crates/fava-cli:fava-cli -- swift "$PWD/examples/fava-groups/crates/fava-groups-native" --out "$PWD/examples/fava-groups/ios/build"`
  - Followed by `xcodegen generate` and simulator build/verification in `examples/fava-groups/ios/`.
