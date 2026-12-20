# Feature Specification: Builder & Lazy API Consistency

**Feature Branch**: `015-builder-and-lazy-api-consistency`
**Created**: 2026-12-02
**Status**: Planned
**Product Authority**: [fava](../../docs/specs/fava.md), [fava-relay and fava-relay-pools](../../docs/specs/relays.md), [Swift Bindings](../../docs/specs/swift-bindings.md), [Boundaries](../../docs/specs/boundaries.md), [Constitution](../../.specify/memory/constitution.md)

## Overview

Unify construction and lazy-read APIs across `fava2` under one consistent convention:

1. **Object construction with optional setup**: `Type::builder(required...).option(...).build()` (consuming `mut self -> Self` setters without `with_` prefix; `Clone`-able builders for UniFFI). Eliminates post-construction `with_*` mutators that diverge across clones/routers and combinatorial `new` + `with_x` constructors.
2. **Router recipes**: Consistent initial-relay factories (`FallbackRouter::build(relays)` matching `AppRouter::build(relays)` and its own UniFFI signature) and pre-install builder configuration (`OutboxRouter::builder(indexers).author_max_write_relays(...).build()`).
3. **Lazy live reads**: Every live read returns a lazy query supporting scope/relay/cache chaining and terminating in `.start()`, eliminating eager `.start()` outliers in `fava-profile`, `fava-blossom`, and `fava-simple-groups` via one shared `SubscribeBuilder::latest` → `LatestQuery<T>` primitive in `fava`.
4. **Session setter uniformity**: Align `fava-blossom` request builders from `.with_signer(...)` to `.with_session(...)` so every effectful builder in `fava2` uses one session door.

## User Scenarios & Testing

### User Story 1 - Single-Door `Fava::builder` Without Post-Construction Divergence (Priority: P1)

An app assembles `Fava` via `Fava::builder(publication_store, event_cache, pool)` chaining optional `.routers(...)`, `.encryption_store(...)`, and `.recent_check_capacity(...)`, ending in `.build()?`. All options are baked in before routers are instantiated and before publication delivery starts.

**Independent Test**: Build `Fava` with `.recent_check_capacity(cap)`, `.encryption_store(store)`, and a `PreparedRouter` that captures `&fava`. Verify the cloned `Fava` inside the router sees the same `encryption_store` and `recent_check_capacity`, and verify a minimal `Fava::builder(store, cache, pool).build()?` works with zero optional calls.

**Acceptance Scenarios**:
1. **Given** required inputs `(publication_store, event_cache, pool)`, **When** calling `Fava::builder(store, cache, pool).build()?`, **Then** `Fava` initializes with empty routers, default recent-check capacity, and no encryption store, and starts delivery automatically.
2. **Given** `.routers(...)`, `.encryption_store(store)`, and `.recent_check_capacity(cap)` chained on `FavaBuilder`, **When** `.build()?` runs, **Then** `subscriptions` is constructed with `cap`, `encryption_store` is stored immutably in `Inner`, routers see both, and delivery starts last.
3. **Given** Swift / UniFFI, **When** constructing `FavaBuilder(store, cache, pool)` and chaining `.routers(...)` / `.recentCheckCapacity(...)` (copying on each step) and `.build()`, **Then** behavior matches Rust with no shared mutable builder state.

---

### User Story 2 - Builder Uniformity in `fava-subscriptions`, `fava-relay`, and Routers (Priority: P1)

`fava-subscriptions`, `fava-relay`, `fava-router-outbox`, and `fava-router-fallback` adopt the same builder/factory discipline:
- `FavaSubscriptions::builder(routing, relay_for, settled).recent_check_capacity(cap).build()` (removes post-construction `with_recent_check_capacity`).
- `Relay::builder(url, transport, input).req_debounce(d).build()` (removes combinatorial `Relay::with_req_debounce`, ready for `014-nip42-support`'s `.auth_policies(...)`).
- `OutboxRouter::builder(indexers).author_max_write_relays(max).build()` returning `PreparedRouter` (applies `author_max_write_relays` before delivery starts; reachable from Swift/UniFFI).
- `FallbackRouter::build(relays)` accepting initial relays in Rust (matching `AppRouter::build(relays)` and UniFFI `fallbackRouter(relays:)`).

**Independent Test**: Construct each type via its builder/factory, verify options take effect prior to first connect/route/delivery, and verify removed combinatorial/post-construction methods no longer exist.

---

### User Story 3 - Lazy `.start()` Reads Across `fava-profile`, `fava-blossom`, and `fava-simple-groups` (Priority: P2)

Callers of `fava.profile(key)`, `fava.blossom_servers(author)`, and `group.metadata(&fava)` receive a lazy `LatestQuery<T>` (not an eagerly started `Live<Option<T>>`), allowing them to chain `.on_relays(...)`, `.only_on_relays(...)`, `.use_relays(...)`, `.with_session(...)`, `.skip_cache()`, `.close_on_eose()`, or `.accepted_staleness(...)` before calling `.start()`.

**Independent Test**: Create `fava.profile(key)`, `fava.blossom_servers(author)`, and `group.metadata(&fava)` without calling `.start()` and verify zero relay requests are opened. Chain `.only_on_relays([r]).skip_cache().start()`, verify the subscription targets only `r` and skips cache, and verify `.live()` keeps the subscription alive until dropped while `.close()`/`.stop()` act immediately.

**Acceptance Scenarios**:
1. **Given** `let q = fava.profile(key);` without `.start()`, **Then** no relay connection or cache observation starts.
2. **Given** `fava.profile(key).only_on_relays([r]).start().live()`, **Then** profile updates stream from `r` and the underlying subscription stays alive while any clone of the `Live<Option<Profile>>` is held.
3. **Given** `fava-profile` and `fava-blossom`, **Then** neither crate duplicates the newest-event `on_change` reducer; both delegate to `fava`'s `SubscribeBuilder::latest`.
4. **Given** Swift / UniFFI `@Live` consumers (`Fava.profile(_:)`, `Fava.blossomServers(for:)`, `SimpleGroup.metadata(_:)`), **Then** existing Swift `@Live` ergonomics continue working via `.start().live()` inside the UniFFI bindings.

---

### User Story 4 - Unified `.with_session(...)` on `fava-blossom` & Chainable `SortedQuery` (Priority: P2)

- `fava-blossom`'s `UploadBuilder`, `DownloadBuilder`, `ListBuilder`, and `DeleteBuilder` replace `.with_signer(Arc<dyn Signer>)` with `.with_session(impl Into<Session>)` (matching `SubscribeBuilder`, `PublishBuilder`, and `LiveQuery`; `Arc<dyn Signer>` still converts via `Into<Session>`, while `Session::ReadOnly` returns `SignError::NoSigner` when auth is required).
- `SortedQuery<V>` forwards `.on_relays`, `.only_on_relays`, `.use_relays`, `.with_session`, and `.skip_cache` to its inner `LiveQuery<V>`.

## Functional Requirements

- **FR-001**: `fava` MUST expose `Fava::builder(publication_store, event_cache, pool) -> FavaBuilder` (`#[must_use]`, `Clone`) with `.routers(...)`, `.encryption_store(...)`, `.recent_check_capacity(...)`, and terminal `.build(self) -> Result<Fava, StoreFailure>`, and MUST remove `Fava::new`, `Fava::with_encryption_store`, and `Fava::with_recent_check_capacity`.
- **FR-002**: `Fava` MUST store `subscriptions`, `publications`, and immutable `encryption_store: Option<Arc<dyn EncryptionStore>>` inside `Arc<Inner>` so every clone and router shares identical configuration without runtime locks.
- **FR-003**: `fava-subscriptions` MUST expose `FavaSubscriptions::builder(routing, relay_for, settled) -> FavaSubscriptionsBuilder` with `.recent_check_capacity(...)` and `.build()`, removing `FavaSubscriptions::with_recent_check_capacity` (and `FavaSubscriptions::new`).
- **FR-004**: `fava-relay` MUST expose `Relay::builder(relay, transport, input) -> RelayBuilder` with `.req_debounce(...)` and `.build()`, removing `Relay::with_req_debounce` (and `Relay::new` so there is one door).
- **FR-005**: `fava-router-outbox` MUST expose `OutboxRouter::builder(indexers) -> OutboxRouterBuilder` with `.author_max_write_relays(Option<usize>)` and `.build() -> PreparedRouter`, removing `OutboxRouter::build(indexers)` as a competing door.
- **FR-006**: `fava-router-fallback` MUST update `FallbackRouter::build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter` to accept initial relays, matching `AppRouter::build` and UniFFI `fallbackRouter(relays:)`.
- **FR-007**: `fava` MUST add `SubscribeBuilder::latest<T>(self, mapper) -> LatestQuery<T>` and `LatestSubscription<T>` (`live()`, `requests()`, `backfill()`, `close()`, `stop()`), ordered by newest `(created_at, id)` without requiring `T: Ord`, and add `#[must_use]` on `FavaBuilder`, `LatestQuery`, `LiveQuery`, `SortedQuery`, and `SubscriptionSet`.
- **FR-008**: `fava-profile::FavaProfile::profile`, `fava-blossom::FavaBlossom::blossom_servers`, and `fava-simple-groups::SimpleGroup::metadata` MUST return `LatestQuery<T>` (lazy, terminated by `.start()`).
- **FR-009**: `fava-blossom` request builders (`UploadBuilder`, `DownloadBuilder`, `ListBuilder`, `DeleteBuilder`) MUST replace `.with_signer(...)` with `.with_session(impl Into<Session>)`.
- **FR-010**: `fava::SortedQuery<V>` MUST forward `.on_relays`, `.only_on_relays`, `.use_relays`, `.with_session`, and `.skip_cache`.
- **FR-011**: UniFFI projections, REPL bindings/scripts, Swift fixtures/apps, and `docs/specs/` MUST be updated in the same change with zero compatibility shims.

## Out of Scope

- NIP-42 authentication mechanics (`014-nip42-support` layers `.auth_policies(...)` cleanly onto `FavaBuilder` and `RelayBuilder` once this lands).
- Simple 0/1-arg constructors (`WebSocketTransport::new`, `SqliteStoreBackend::open`, `JsonPublicationStore::new`, `LocalSigner::generate`, `AppRouter::build`, `fava-scope::Scope`) and internal cycle-breaking plumbing (`FavaRouting::install`, `FavaEvents::on_change`, `FavaPublications::open` + `start_delivery`).
- Minor positional `Option` cleanups (`BlossomUrl::new`, `Tag::coordinate`, `SimpleGroup::join_request`, `fava-nip49::encrypt`) — separate follow-up if wanted.

## Open Product Calls (Confirm Before Implementation)

1. **Terminal verb on `Fava::builder(...)`**: `.build()?` (recommended: matches Rust idiom `tokio::runtime::Builder::build()` and every other `*::builder()` in `fava2`) vs `.start()?` (signals starting background delivery).
2. **Scope of eager-read migration**: Include the 3 eager reads (`fava-profile`, `fava-blossom`, `fava-simple-groups::metadata`) via `LatestQuery<T>` in this plan, or split them into a separate PR after the constructors/builders?
