# Phase 0 Research: Idiomatic Rust & `fava2` Builder / Lazy API Conventions

**Date**: 2026-12-02
**Feature**: `015-builder-and-lazy-api-consistency`
**Question**: What is most idiomatic and correct across `.build()`, `.start()`, and `*::builder()` / `*Builder::new()` in Rust + Swift/UniFFI + `fava2`, and which crates should adopt it?

---

## Decision 1: Entry Point — `Type::builder(required...)` vs `TypeBuilder::new(...)`

- **Decision**: Use **`Type::builder(required_args) -> TypeBuilder`** in Rust everywhere a type has optional configuration. In UniFFI/Swift, project `TypeBuilder` with `#[uniffi::constructor(name = "new")]` (producing `TypeBuilder(...)`), matching existing `FavaRelayPoolsBuilder(transport:)`.
- **Rationale**:
  - Rust API Guidelines & ecosystem standard (`http::Request::builder()`, `reqwest::Client::builder()`, `fava_relay_pools::FavaRelayPools::builder(transport)`): callers import only `Type`; autocomplete on `Type::` immediately discovers `builder`; required arguments are enforced at compile time by `::builder(required...)` rather than failing at `.build()`.
  - `TypeBuilder::new(...)` forces extra imports and hides the builder from `Type::` discovery. It is only needed in UniFFI because Swift projects constructors directly on the exported `uniffi::Object` (`FavaBuilder(...)`, `FavaRelayPoolsBuilder(...)`).
  - Simple 0/1-arg types without optional knobs stay plain `::new` / `::open` / `::build` (`WebSocketTransport::new`, `SqliteStoreBackend::open`, `AppRouter::build(relays)`, `FallbackRouter::build(relays)`).
- **Alternatives considered**:
  - Standalone `FavaBuilder::new(...)` as the Rust entry point: rejected for extra import clutter and inconsistency with `FavaRelayPools::builder(...)`.
  - Keeping both `Type::new(...)` and `Type::builder(...)`: rejected under Constitution Principle III ("One Way to Do a Thing").

---

## Decision 2: Terminal Verb — `.build()` vs `.start()` vs `.send()` / `.get()`

- **Decision**: Enforce a clean, ecosystem-idiomatic two-tier verb rule across `fava2`:
  1. **Constructing a configured object (`Type::builder(...)`) → `.build()`**
     - `Fava::builder(store, cache, pool)...build() -> Result<Fava, StoreFailure>`
     - `FavaRelayPools::builder(transport).req_debounce(...).build(input) -> FavaRelayPools` (existing)
     - `FavaSubscriptions::builder(routing, relay_for, settled).recent_check_capacity(...).build() -> FavaSubscriptions`
     - `Relay::builder(url, transport, input).req_debounce(...).build() -> Relay`
     - `OutboxRouter::builder(indexers).author_max_write_relays(...).build() -> PreparedRouter`
  2. **Launching a lazy operation / live read → `.start()`** (and `.start_closed()`)
     - `fava.subscribe(filters)...start()`
     - `fava.publish(draft)...start()`
     - `LiveQuery::start()`, `SortedQuery::start()`, `SubscriptionSet::start()`
     - `LatestQuery::start()` (new: powers `fava.profile(key)`, `fava.blossom_servers(author)`, `group.metadata(&fava)`)
  3. **One-shot reads & HTTP transfers (unchanged)**:
     - Sync cache query: `fava.query(filters)...get()`
     - One-shot async HTTP (`fava-blossom`): `.send()`, `.bytes()`, `.stream()` (matches `reqwest`)
     - Event drafts: `.finalize(pubkey)` / `Into<EventBuilder>`
- **Rationale**:
  - In Rust (`tokio::runtime::Builder::build()`, `reqwest::ClientBuilder::build()`, `http::request::Builder::body()`), `*Builder` constructing the main configured handle uses **`.build()`** — even when the built handle starts background worker tasks (`tokio::runtime::Builder::build()` spawns OS worker threads; `Relay::builder(...).build()` spawns its relay loop; `Fava::builder(...).build()` starts `publications.start_delivery()`).
  - Conversely, **`.start()`** is reserved for lazy *operation* handles created by a verb method (`fava.subscribe()`, `fava.publish()`, `fava.profile()`) — matching Pablo's 2026-11-02 ruling (`docs/specs/fava.md:439`: *".start() determines that whatever was provided via all the chained-methods should start taking effect; nothing happens until .start() is called!"*).
  - **Open subjective nuance**: Because `Fava::builder(...).build()?` also boots background publication delivery, `Fava::builder(...).start()?` is a reasonable alternative if Pablo prefers emphasizing service startup on `Fava` specifically. We recommend `.build()?` for 100% `*::builder() -> .build()` uniformity and flag the choice cleanly.
- **Alternatives considered**:
  - Putting `fava.start()` on a live `Fava` returned by `Fava::new(...)`: rejected because it creates a half-initialized `Fava` where callers can forget `.start()` or call it twice, and forces runtime state guards across `Arc<Fava>` in UniFFI.
  - Renaming `FavaRelayPoolsBuilder::build`, `RelayBuilder::build`, etc. to `.start()`: rejected because `OutboxRouter::builder(...).build()` and `FavaRelayPools::builder(...).build()` construct inert objects, not started operations.

---

## Decision 3: Setter Style — Consuming `mut self -> Self`, No `with_` Prefix (Except `.with_session`)

- **Decision**:
  - All builder setters take **`mut self -> Self`** (consuming by value), matching every existing builder in `fava2` (`FavaRelayPoolsBuilder`, `SubscribeBuilder`, `PublishBuilder`, `QueryBuilder`, `EventBuilder`, `UploadBuilder`, `DownloadBuilder`, `ListBuilder`, `DeleteBuilder`).
  - UniFFI projects each setter as `&self -> Arc<Self>` returning `Arc::new(self.clone().setter(...))` (tested in `crates/fava/src/uniffi/tests.rs:59`).
  - Drop redundant `with_` prefixes on object-construction builders: `.routers(...)`, `.encryption_store(...)`, `.recent_check_capacity(...)`, `.req_debounce(...)`, `.author_max_write_relays(...)`.
  - Keep **`.with_session(impl Into<Session>)`** across all operation/request builders, and migrate `fava-blossom`'s `.with_signer(Arc<dyn Signer>)` to `.with_session(impl Into<Session>)` (`Arc<dyn Signer>` already implements `Into<Session>`).
- **Rationale**:
  - `mut self -> Self` moves non-`Copy` types cleanly (`impl EncryptionStore`, `FavaRelayPoolsBuilder`, `Vec<PreparedRouter>`), prevents accidental reuse after `.build()`, and projects cleanly to Swift copy-builders.
  - `FavaBuilder` can be non-generic and `#[derive(Clone)]` because `fava-publications` already implements `impl<S: PublicationStore + ?Sized> PublicationStore for Arc<S>` (`crates/fava-publications/src/lib.rs:309`). Boxing `Arc::new(publication_store)` inside `Fava::builder(...)` keeps `FavaBuilder` `Clone` and UniFFI-ready with zero extra traits.
- **Alternatives considered**:
  - `&mut self -> &mut Self` setters: rejected because they cannot move owned values cleanly (`impl EncryptionStore`, `FavaRelayPoolsBuilder`) without wrapping every field in `Option` and breaking consistency with all existing `fava2` builders.

---

## Decision 4: Alignment with Draft `specs/009-fava-reactivity-and-facade-hygiene`

- **Decision**: Move `subscriptions`, `publications`, and `encryption_store: Option<Arc<dyn EncryptionStore>>` into `fava::Inner` (`pub struct Fava { inner: Arc<Inner> }`), initialized once inside `FavaBuilder::build()` before routers are instantiated. Do **not** add Spec 009's `Mutex<Option<Arc<dyn EncryptionStore>>>` or `LruCache::resize` in-place mutation.
- **Rationale**:
  - Spec 009 (Draft, unmerged) only proposed `Mutex` + `LruCache::resize` because it kept post-construction `Fava::with_encryption_store` and `Fava::with_recent_check_capacity`.
  - Moving both options onto `FavaBuilder` (and `recent_check_capacity` onto `FavaSubscriptionsBuilder`) eliminates the clone/router divergence **structurally**, with zero locks and zero runtime LRU resizing.
  - Also fulfills Spec 009 FR-007 by placing `#[must_use]` on `FavaBuilder`, `LatestQuery`, `LiveQuery`, `SortedQuery`, and `SubscriptionSet`.
- **Alternatives considered**:
  - Keeping post-construction `with_*` with interior mutability: rejected as unnecessary locking and mutable-after-startup state.

---

## Decision 5: Shared `SubscribeBuilder::latest` → `LatestQuery<T>` for Single-Entity Reads

- **Decision**: Add `SubscribeBuilder::latest<T>(self, mapper: impl Fn(&Event) -> Option<T> + Send + Sync + 'static) -> LatestQuery<T>` and `LatestSubscription<T>` in `fava`. Migrate all three eager reads (`fava-profile::FavaProfile::profile`, `fava-blossom::FavaBlossom::blossom_servers`, `fava-simple-groups::SimpleGroup::metadata`) to return `LatestQuery<T>`. Also forward scope/relay/cache setters on `SortedQuery<V>`.
- **Rationale**:
  - Codebase audit revealed `fava-profile` (`read_profile`) and `fava-blossom` (`subscribe_server_list`) duplicate the exact same 35-line `Value<Option<Arc<Event>>>` + `on_change` newest-event `(created_at, id)` reducer + `keep_alive(Arc<Subscription>)` boilerplate — solely because `LiveQuery<V>` / `SortedQuery<V>` require `V: Ord` (which `Profile` and `ServerList` do not implement) and return multi-item collections instead of `Option<T>`.
  - `LatestQuery<T>` wraps `SubscribeBuilder` directly, so it supports **every** `SubscribeBuilder` option (`.on_relays`, `.only_on_relays`, `.use_relays`, `.with_session`, `.skip_cache`, `.close_on_eose`, `.accepted_staleness`, `.without_accepted_staleness`, `.groupable`) with zero `Ord` bound on `T`.
  - `LatestSubscription<T>` exposes `.live() -> Live<Option<T>>` (retaining the underlying subscription via `keep_alive`, matching `ValueSubscription::live()`), `.requests() -> Live<Arc<[RelayRequest]>>`, `.backfill() -> Live<Backfill>`, `.close()`, and `.stop()`.
  - `profile_for_edit` and `resolve_author_servers` simplify to `fava.profile(key).close_on_eose().start()` / `fava.blossom_servers(author).close_on_eose().start()` — deleting both duplicate helper modules' reducers.
  - **Swift / UniFFI ergonomics preserved**: `uniffi_profile`, `uniffi_blossom_servers`, and `uniffi_metadata` call `.start().live()` internally, keeping Swift's `@Live(key) { fava in fava.profile(key) }` unchanged (matching `docs/specs/swift-bindings.md` A18/A19 where Swift avoids bare subscriptions).
  - `SimpleGroup::metadata_query` remains `pub(crate) -> SortedQuery<SimpleGroupMetadata>` for `LiveQuery::bind_first` inside `SimpleGroupQueries::with_metadata`.
- **Alternatives considered**:
  - Requiring `Ord` on `Profile` and `ServerList` to use `SortedQuery`: rejected because `EventBuilder` has no meaningful total order and `SortedQuery` lacks `close_on_eose` and `backfill()` needed by `profile_for_edit` / `resolve_author_servers`.
  - Keeping eager `Live<Option<T>>` returns on those three methods: rejected because callers cannot scope relays, set sessions, skip cache, or stop subscriptions — directly violating Constitution Principle III.

---

## Decision 6: Router Assembly Consistency (`OutboxRouter` & `FallbackRouter`)

- **Decision**:
  - **`fava-router-outbox`**: Replace `OutboxRouter::build(indexers)` with `OutboxRouter::builder(indexers) -> OutboxRouterBuilder` (with `.author_max_write_relays(Option<usize>)` and `.build() -> PreparedRouter`). Keep runtime mutators (`add`, `remove`, `set`, `set_author_max_write_relays`) on the installed `OutboxRouter` handle. Add UniFFI `OutboxRouterBuilder` (or optional param on `outboxRouter`) so Swift can configure `author_max_write_relays` pre-install.
  - **`fava-router-fallback`**: Update Rust `FallbackRouter::build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter` to accept initial relays, eliminating the post-`Fava::new` setup race and matching both `AppRouter::build(relays)` and its own UniFFI `fallbackRouter(relays:)` projection.
  - **`fava-router-app`**: Keep `AppRouter::build(relays)` unchanged (1 required arg, zero optional config).
- **Rationale**: Eliminates the post-`Fava::new` race against restored publication delivery and unifies Rust and UniFFI router factories.

---

## Decision 7: What Explicitly Stays Plain (Non-Builders)

- **0/1-arg stores, transport, signers, value types**: `WebSocketTransport::new()`, `EventStore::new(backend)`, `MemoryStoreBackend::new(cap)`, `SqliteStoreBackend::open(path)`, `JsonPublicationStore::new(dir)`, `MemoryPublicationStore::new()`, `FsEncryptionStore::new(dir)`, `LocalSigner::generate()`, `AppRouter::build(relays)`, `FallbackRouter::build(relays)`, `fava-scope::Scope`.
- **Internal cycle-breaking plumbing hidden behind `FavaBuilder`**: `FavaRouting::new()` + `install(routers)`, `FavaEvents::new(cache)` + `on_change(...)`, `FavaPublications::open(store)` + `start_delivery(...)` (needed for manual-delivery tests and init-order cycle breaking).
