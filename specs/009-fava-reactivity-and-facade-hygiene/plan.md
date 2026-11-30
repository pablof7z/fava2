# Implementation Plan: Reactivity, Facade State Unification, and Local Crypto/FS Store Hygiene

- **Branch**: `009-fava-reactivity-and-facade-hygiene`
- **Date**: 2026-12-01
- **Input**: [Feature specification](spec.md), [Research](research.md)

## Summary

Land seven surgical fixes across `fava`, `fava-observations`, `fava-subscriptions`, `fava-encryption-store-fs`, and `fava-signer-local`:
1. Per-operation active-slot refcounting in `NestedQueries::sweep` so rebinding a `Filter` stops detached `LiveQuery` subscriptions even when external clones exist.
2. Replace `generic_tags` empty check with `filter.matches_nothing()` in `fava-observations` `Anchor::of`.
3. Surface nested query requests (transitively, via cached non-owning `request_view()`) in `Subscription::requests()`.
4. Move `subscriptions`, `publications`, and `encryption_store` inside `fava::Inner` and resize `fava-subscriptions::Checks` in place.
5. Add an `AtomicU64` sequence suffix and error cleanup to `fava-encryption-store-fs` `.partial` writes.
6. Implement `Encryptor for LocalSigner`, move cheap NIP-04/NIP-44 framing checks ahead of ECDH/HKDF/RNG, and switch `LocalSigner`'s `Debug` to `.finish_non_exhaustive()` with a redaction test (explicitly excluding owner-gated `zeroize`).
7. Re-export `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, `StoreFailure` from `fava`, add `#[must_use]` on lazy query types, and fix `docs/specs/fava.md` A43 + `crates/fava/src/lib.rs` doc typos.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Modified crates | `fava`, `fava-observations`, `fava-subscriptions`, `fava-encryption-store-fs`, `fava-signer-local` |
| New dependencies | None (`fava-event-builder` promoted from dev-dep to normal dep in `fava-signer-local`; already a normal dep of `fava-signer`) |
| Excluded / owner-gated | `zeroize` in `fava-signer-local`/`fava-nip49` (Audit Part 2B #8); `WeakFava` cycle break (Plan `006`); detached thread naming / `fava-uniffi` worker count |
| Validation | Unit, integration, and rustdoc tests across `fava`, `fava-observations`, `fava-subscriptions`, `fava-encryption-store-fs`, and `fava-signer-local`, plus full workspace build |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Preserves A5 (shared `Fava` state across clones), A11 (`fava` re-exports), and A39 (no runtime cycle guard); reconciles A43 in `docs/specs/fava.md`; keeps `zeroize` gated on owner approval per `AGENTS.md`. |
| II. One Owner per Concern | Each fix stays inside its owner: nested query teardown & facade assembly in `fava`, filter anchor routing in `fava-observations`, recent-check capacity in `fava-subscriptions`, temp-file atomicity in `fava-encryption-store-fs`, local crypto framing & `Encryptor` in `fava-signer-local`. |
| III. One Way to Do a Thing | `Subscription::requests()` and `ValueSubscription::requests()` share one non-owning `request_view()` composition; `LocalSigner` works directly with `Draft::encrypt(&local_signer)` just like `&fava` and `&dyn Signer`; `Anchor::of` reuses `FilterSnapshot::matches_nothing()`. |
| IV. Build the Smallest Sound Design | Small, surgical edits with zero new crates, zero new dependencies, and zero speculative cycle-detection or memory-wiping machinery. |
| V. Prefer Clean Breaks to Technical Debt | Cleans up split fields on `Fava`, broken rustdoc links, and A43 spec drift directly in place with no shims. |

All five constitution principles pass.

## Concrete File-by-File Changes

### 1. `fava` (`crates/fava`) — Nested Query Teardown, `Subscription::requests()`, Unified `Arc<Inner>`, Re-Exports, `#[must_use]`, and Docs

- **`crates/fava/src/live_query.rs`**:
  - Add `#[must_use = "a live query does nothing until `.start()` or placed in a filter"]` on `LiveQuery` (`:152`) and `#[must_use = "a sorted query does nothing until `.start()`"]` on `SortedQuery` (`:395`).
  - Add `active: usize` to `Entry` (`:491-500`) and helper methods on `NestedQueries`:
    - `started_for_slot` (or returning/recording touched key in a slot-evaluation `Vec<usize>`) increments `entry.active += 1` for both cache-hit `held()` and newly inserted entries; standalone `LiveQuery::start` / `SortedQuery::start` keeps `active >= 1` for its lifetime.
    - `release_keys(&self, keys: &[usize])` decrements `entry.active` (`saturating_sub(1)`) under `self.state.lock()`.
    - `sweep(&self)` (`:604-636`): remove entries where `entry.active == 0 || entry.node.strong_count() == 0`, stop their subscriptions and child `NestedQueries`, and call `self.changed()` if any were removed.
    - Keep `entry.node.strong_count() > 0` inside `held()` (`:662`) as an ABA guard.
  - In `NestedQueries::request_view()` (`:781-817`): replace `subscription.requests()` at `:803` with `subscription.owner.request_view()` so cached request views stay non-owning while recursively including nested queries of nested subscriptions (transitive multi-hop visibility).
  - Update `ValueSubscription::requests()` doc comment (`:447-448`) to note it surfaces transitive nested query requests.
- **`crates/fava/src/filter.rs`**:
  - In `Filter::under` (`:388-395`): hold `previous: Mutex<Vec<usize>>` inside the `self.fields.list.live().map(...)` closure. On each evaluation:
    1. Evaluate `slots` collecting active nested keys touched in this evaluation (incrementing `active` for each).
    2. Swap `previous` with the new key list and call `started.release_keys(&old_keys)`.
    3. Call `started.sweep()`.
- **`crates/fava/src/live_query/subscription_set.rs`**:
  - Add `#[must_use = "a subscription set does nothing until `.start()`"]` on `SubscriptionSet` (`:5`).
- **`crates/fava/src/lib.rs`**:
  - Re-exports (`:23-34`): change `EventBuilder` (`:24`) and `PublicationId`, `PublicationState`, `PublishError`, `StoreFailure` (`:32-34`) to `pub use`.
  - Unify `Fava` state inside `Inner` (`:50-60, 152-157, 201-228, 234-237, 265-267, 307-314, 377-380, 394, 444, 467-473`):
    - Move `subscriptions: FavaSubscriptions`, `publications: FavaPublications`, and `encryption_store: Mutex<Option<Arc<dyn EncryptionStore>>>` into `Inner`.
    - Simplify `pub struct Fava { inner: Arc<Inner> }`.
    - `with_recent_check_capacity` calls `self.inner.subscriptions.resize_recent_check_capacity(capacity)` (in place) and returns `self`.
    - `with_encryption_store` sets `*self.inner.encryption_store.lock().expect(...) = Some(Arc::new(store))` and returns `self`.
    - `decrypt` and `encrypt_from_session` clone the `Option<Arc<dyn EncryptionStore>>` out of `self.inner.encryption_store.lock()`.
  - `SubscriptionOwner` & `Subscription::requests()` (`:1003-1050`):
    - Add `request_view: OnceLock<Live<Arc<[RelayRequest]>>>` to `SubscriptionOwner`.
    - Implement `SubscriptionOwner::request_view(&self) -> Live<Arc<[RelayRequest]>>` combining `[self.demand.requests().map(Arc::clone), self.nested.request_view()].all()` and flattening into `Arc<[RelayRequest]>` without capturing `Arc<SubscriptionOwner>`.
    - Implement `Subscription::requests(&self)` as `self.owner.request_view().keep_alive(Arc::clone(&self.owner))`.
  - Doc fixes:
    - `:134` (`PreparedRouter::new`): *"so `fava.router::<R>()` inside `build` returns `None`"*.
    - `:231-232` (`with_recent_check_capacity`) and `:375` (`with_encryption_store`): document that updates apply across all `Fava` clones and installed routers.
    - `:320` (`subscriptions_open`): fix broken link ``[`relays`](Self::relays)`` -> ``[`pool`](Self::pool)``.
- **Tests in `crates/fava/src/live_query_tests.rs` & `crates/fava/src/lib.rs`**:
  - Test rebinding a `Filter` while holding a clone of the `LiveQuery` stops the nested subscription and closes its relay REQ immediately.
  - Test sharing a `LiveQuery` across two fields/filters keeps it open until the last reference rebinds.
  - Test `Subscription::requests()` exposes 1-hop and 2-hop nested requests, updates on rebind, keeps `ptr_eq`, and drops `SubscriptionOwner` cleanly when all handles drop.
  - Test `Fava::with_encryption_store` and `Fava::with_recent_check_capacity` propagate to an earlier `fava.clone()`.
  - Compile-test re-exports `fava::{EventBuilder, PublicationId, PublicationState, PublishError, StoreFailure}`.

### 2. `fava-subscriptions` (`crates/fava-subscriptions`) — In-Place `Checks` Resize

- **`crates/fava-subscriptions/src/lib.rs`**:
  - Add `Checks::resize(&self, capacity: NonZeroUsize)` (`:158-164`) invoking `self.latest.lock().expect("recent checks lock poisoned").resize(capacity)`.
  - Update `FavaSubscriptions::with_recent_check_capacity(self, capacity: NonZeroUsize) -> Self` (`:527-530`) to call `self.checks.resize(capacity)` (and expose `pub fn resize_recent_check_capacity(&self, capacity: NonZeroUsize)` if needed by `Fava` through `&self` inside `Arc<Inner>`).
  - Add unit test verifying a cloned `FavaSubscriptions` observes the resized capacity.

### 3. `fava-observations` (`crates/fava-observations`) — `Anchor::of` `matches_nothing()`

- **`crates/fava-observations/src/routing.rs`**:
  - Replace `:26` `if filter.generic_tags.values().any(BTreeSet::is_empty)` with `if filter.matches_nothing()`.
  - Add unit test verifying empty `ids`, `authors`, `kinds`, and generic tags each resolve to `Anchor::Empty` and produce zero candidates on matching events.

### 4. `fava-encryption-store-fs` (`crates/encryption-store/fs`) — Race-Free `.partial` Suffix

- **`crates/encryption-store/fs/src/lib.rs`**:
  - Add `static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);`.
  - In `write()` (`:55-60`): build `partial = path.with_extension(format!("{}.{}.partial", std::process::id(), NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed)))`; if `std::fs::write(&partial, plaintext)` or `std::fs::rename(&partial, path)` fails, remove `&partial` (`let _ = std::fs::remove_file(&partial);`) before returning `Err`.
- **`crates/encryption-store/fs/src/tests.rs`**:
  - Add a concurrent multi-thread stress test writing/reading the same `(reader, peer, ciphertext)` key and asserting zero corrupted reads and zero leftover `.partial` files.

### 5. `fava-signer-local` (`crates/fava-signer-local`) — `Encryptor`, Fast-Fail Framing, and `Debug` Redaction

- **`crates/fava-signer-local/Cargo.toml` & `BUILD.bazel`**:
  - Move `fava-event-builder.workspace = true` from `[dev-dependencies]` to `[dependencies]`.
  - Add `"//crates/fava-event-builder:lib"` to `rust_library` `deps` in `BUILD.bazel`.
- **`crates/fava-signer-local/src/nip04.rs`**:
  - Split `pub(crate) fn parse(text: &str) -> Result<(Vec<u8>, [u8; 16]), SignerError>` (`?iv=` + base64 decode + 16-byte IV) from `decrypt_parsed(shared_x, ciphertext, iv)`.
- **`crates/fava-signer-local/src/nip44.rs`**:
  - Extract `pub(crate) fn check_plaintext(plaintext: &str) -> Result<&[u8], SignerError>` (`1..=65535` bytes) and `pub(crate) fn parse(payload: &str) -> Result<ParsedPayload, SignerError>` (`!starts_with('#')`, base64 length `132..=87472`, base64 decode, decoded length `99..=65603`, `data[0] == 2`).
- **`crates/fava-signer-local/src/lib.rs`**:
  - Change `Debug for LocalSigner` (`:35`) from `.finish()` to `.finish_non_exhaustive()`.
  - Add `impl fava_event_builder::Encryptor for LocalSigner` delegating to `fava_event_builder::Encryptor::encrypt(self as &dyn Signer, peer, plaintext)`.
  - Reorder `Nip04::decrypt` (`:169-172`), `Nip44::encrypt` (`:180-184`), and `Nip44::decrypt` (`:186-190`) to run `nip04::parse`, `nip44::check_plaintext`, and `nip44::parse` **before** calling `shared_x(&self.0, peer)`, `conversation_key`, or `random()?`.
- **`crates/fava-signer-local/src/tests.rs`**:
  - Add `draft.encrypt(&local_signer)` test.
  - Add fast-fail tests passing an invalid peer key (`PublicKey::from_byte_array([0xff; 32])`) with malformed NIP-04 / empty NIP-44 plaintext / malformed NIP-44 payload and asserting the framing/length error returns instead of the curve-point error.
  - Add `Debug` redaction test asserting `format!("{signer:?}")` includes `public_key`, includes `..`, and contains neither the private-key hex nor `nsec`.

### 6. Canonical Spec Update

- **`docs/specs/fava.md`**:
  - Update A43 (`:954-955`): replace *"A cycle (A39, not guarded) is never current, so it holds."* with an accurate statement that cyclic `Filter -> LiveQuery -> Filter` graphs are unsupported and unguarded (A39) and overflow the stack synchronously at `start()`.
