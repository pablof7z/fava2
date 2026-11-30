# Research & Design Decisions: Reactivity, Facade State Unification, and Local Crypto/FS Store Hygiene

## 1. Per-Operation Active-Slot Refcounting in `NestedQueries::sweep`

- **Problem**: `crates/fava/src/live_query.rs:607-612` identifies dead nested entries via `entry.node.strong_count() == 0`. That works only when the caller created the `LiveQuery` inline and kept no clone. As soon as an app keeps a `LiveQuery` handle in a variable or struct, rebinding a `Filter` field leaves `strong_count() >= 1`, leaking the nested `Subscription` and its relay `REQ` forever.
- **Subtlety with `fava-live::Live::map` drop ordering**: In `crates/fava/src/filter.rs:390-395`, `self.fields.list.live().map(move |slots| { ... started.sweep(); fields })` runs the closure *before* `Live` replaces and drops the previous `Arc<Vec<Started>>`. Relying solely on a `Drop` guard inside `Started` would not have decremented before `started.sweep()` runs inside the `map` closure (and an external snapshot of `slots` could also delay dropping `Started`).
- **Decision**: Track active references explicitly per operation in `NestedQueries` with a per-`Filter::under` previous-keys tracker:
  - Add `active: usize` to `Entry` in `crates/fava/src/live_query.rs:491-500`.
  - When a `Filter::under` `map` closure evaluates a new `slots: &[Slot]`:
    1. Open a fresh `Vec<usize>` (or `BTreeMap<usize, usize>`) recording every nested `key` touched by `slot.started(&started)` during this evaluation (incrementing `entry.active += 1` for each key touched by this filter's slots, including both cache-hit `held()` and newly started entries).
    2. Decrement `entry.active -= 1` for every key in this `Filter::under`'s `previous_keys` mutex (from the prior evaluation).
    3. Swap `previous_keys = new_keys`.
    4. Call `started.sweep()`, which removes and stops every entry where `entry.active == 0 || entry.node.strong_count() == 0`.
  - For standalone `LiveQuery::start` / `SortedQuery::start` (and `without`/`intersect` sub-queries inside a parent `NestedQueries`), calling `started()` outside a `Filter::under` evaluation holds `active >= 1` for the lifetime of that `NestedQueries` until `stop()`.
  - Keep `entry.node.strong_count() > 0` inside `held()` (`live_query.rs:662`) as an ABA guard against pointer-address reuse after a node was deallocated.
- **Why this works cleanly**:
  - Zero timing race with `fava-live`'s snapshot replacement or `Drop` ordering.
  - Incrementing new keys *before* decrementing old keys ensures a `LiveQuery` that remains in the rebound filter (or in another field/filter of the same subscription) never drops to `active == 0` and is never torn down and restarted.
  - A `LiveQuery` bound in two fields (`authors(q)` and `pubkeys(q)`) has `active == 2`; rebinding one field drops it to `1`; rebinding the second drops it to `0` and stops it immediately, even if the caller holds `q.clone()`.
  - When a `without`/`intersect` entry drops to `active == 0`, `sweep()` removes it and calls `child.stop()`, stopping its entire child key space.

## 2. `Anchor::of` Using `FilterSnapshot::matches_nothing()`

- **Decision**: Replace `if filter.generic_tags.values().any(BTreeSet::is_empty)` at `crates/fava-observations/src/routing.rs:26` with `if filter.matches_nothing()`.
- **Rationale**: `FilterSnapshot::matches_nothing()` (`crates/fava-primitives/src/filter.rs:184-189`) already checks all four empty-set conditions (`ids`, `authors`, `kinds`, and `generic_tags`). Reusing it directly eliminates the mismatch in 1 line with zero new helpers.

## 3. `Subscription::requests()` Surfacing Nested Requests (Transitive Nuance & Lifetime Safety)

- **Problem**: `Subscription::requests()` (`crates/fava/src/lib.rs:1044-1050`) exposes only `self.owner.demand.requests()`. Meanwhile `NestedQueries::request_view()` (`crates/fava/src/live_query.rs:781-817`) already exists and is used by `ValueSubscription::requests()`.
- **Transitive nuance**: `NestedQueries::request_view()` (`live_query.rs:801-806`) collects `subscription.requests()` for each nested `Subscription` plus `child.request_view()` for each `without`/`intersect` child space. Previously, because `Subscription::requests()` ignored `owner.nested`, `NestedQueries::request_view()` was only 1 hop deep (documented at `live_query.rs:447-448`: *"not that of the queries in their filters' fields"*).
- **Decision**:
  1. Add `request_view: OnceLock<Live<Arc<[RelayRequest]>>>` on `SubscriptionOwner` (`crates/fava/src/lib.rs:1003-1011`).
  2. Implement `SubscriptionOwner::request_view(&self) -> Live<Arc<[RelayRequest]>>`, combining `[self.demand.requests().map(Arc::clone), self.nested.request_view()].all()` into one flattened `Live<Arc<[RelayRequest]>>` — holding **no** strong `Arc<SubscriptionOwner>` inside the cached `OnceLock` graph (preventing a self-reference cycle!).
  3. Implement `Subscription::requests(&self) -> Live<Arc<[RelayRequest]>>` as `self.owner.request_view().keep_alive(Arc::clone(&self.owner))` (preserving `ptr_eq` semantics for callers while keeping `self.owner` alive as long as the caller holds the returned `Live`).
  4. Update `NestedQueries::request_view()` (`live_query.rs:803`) to call `subscription.owner.request_view()` (non-owning!) instead of `subscription.requests()` so the cached `NestedQueries::request_view` does not hold extra strong `Arc<SubscriptionOwner>` pointers, while still surfacing multi-hop nested queries **transitively**!
  5. Update doc comments on `Subscription::requests()` (`crates/fava/src/lib.rs:1042`) and `ValueSubscription::requests()` (`crates/fava/src/live_query.rs:447-448`) to document full transitive nested request visibility.
- **Verification against existing tests**:
  - `query_composition_tests.rs:158` (`shown.requests().ptr_eq(&shown.requests())`): passes because both `NestedQueries::request_view` and `SubscriptionOwner::request_view` are cached in `OnceLock`.
  - `query_composition_tests.rs:795` (`child.requests().snapshot().is_empty()` for `start_closed()`): passes because captured ancestors live in `nested.bound`, not `nested.state.started`, while `child`'s own nested queries start closed.
  - `live_query_tests.rs:363, 431`: inner nested subscriptions with no further nested queries still report their own requests cleanly.

## 4. Unifying `Fava` State Inside `Arc<Inner>` and In-Place `Checks` Resize

- **Problem**: `Fava` currently stores `subscriptions`, `publications`, and `encryption_store` outside `Arc<Inner>` (`crates/fava/src/lib.rs:152-157`). Calling `with_encryption_store` or `with_recent_check_capacity` mutates only the receiver value and replaces `self.checks = Arc::new(Checks::new(capacity))` (`crates/fava-subscriptions/src/lib.rs:528`), diverging from routers built inside `Fava::new` and any earlier `fava.clone()`.
- **Decision**:
  - Move `subscriptions: FavaSubscriptions`, `publications: FavaPublications`, and `encryption_store: Mutex<Option<Arc<dyn EncryptionStore>>>` inside `fava::Inner`, reducing `Fava` to `pub struct Fava { inner: Arc<Inner> }`.
  - In `fava-subscriptions` (`crates/fava-subscriptions/src/lib.rs:154-163, 527-530`), add `Checks::resize(&self, capacity: NonZeroUsize)` calling `self.latest.lock().expect("recent checks lock poisoned").resize(capacity)`, and have `FavaSubscriptions::with_recent_check_capacity` call `self.checks.resize(capacity)` in place instead of swapping `self.checks`.
  - In `Fava::with_encryption_store(self, store: impl EncryptionStore) -> Self`, write `Some(Arc::new(store))` into `self.inner.encryption_store.lock()`.
- **Rationale**:
  - Satisfies `docs/specs/fava.md:1475` (A5) completely with zero API signature breakage (`with_recent_check_capacity` and `with_encryption_store` keep their fluent `self -> Self` signatures).
  - Resizing `LruCache` in place preserves recent checks already recorded (shrinking LRU entries if smaller) and keeps every clone of `FavaSubscriptions` pointing to the same `Arc<Checks>`.
  - Leaves `Fava` as a single `Arc<Inner>`, making Plan `006`'s `Weak<Inner>` cycle break for `fava-router-outbox` trivial without introducing `WeakFava` prematurely in `009`.

## 5. Reconciling `docs/specs/fava.md` A43 Cycle Claim

- **Problem**: `docs/specs/fava.md:954-955` (A43) claims: *"A cycle (A39, not guarded) is never current, so it holds."* In reality, `NestedQueries::started()` (`crates/fava/src/live_query.rs:541`) invokes `(node.start)(...)` synchronously before inserting `key` into `state.started` (`:575`), and `node.start` (`:224`) calls `builder.start()` which allocates a fresh `NestedQueries` without `key` in `bound`. A self-referential `Filter -> LiveQuery -> Filter` therefore stack-overflows synchronously at `start()`.
- **Decision**: Correct `docs/specs/fava.md:954-955` (A43) to state that cycles are unsupported and unguarded (per A39) and overflow the stack synchronously at `start()` rather than holding.
- **Alternatives considered**: Adding a thread-local in-progress stack to detect cycles and return an empty non-current `Piece` at runtime — rejected under Constitution Principle IV and `AGENTS.md` (*"Ask before adding safety machinery"*), since A39 explicitly chose not to guard cycles and no real filter graph is cyclic.

## 6. `fava-encryption-store-fs` Temp-File Concurrency Fix

- **Decision**: Add `static NEXT_PARTIAL: AtomicU64 = AtomicU64::new(0);` in `crates/encryption-store/fs/src/lib.rs`, name temp files `path.with_extension(format!("{}.{}.partial", std::process::id(), NEXT_PARTIAL.fetch_add(1, Ordering::Relaxed)))`, and remove `&partial` (`let _ = std::fs::remove_file(&partial);`) if `std::fs::write` or `std::fs::rename` returns `Err`.
- **Rationale**: Same-process concurrent writes for the same `(reader, peer, ciphertext)` can no longer truncate each other's temp file before `fs::rename`, and failed writes never leak `.partial` debris.

## 7. `fava-signer-local` Ergonomics, Fast-Fail Framing, and `Debug` Redaction

- **Decision**:
  1. Promote `fava-event-builder` from `[dev-dependencies]` to `[dependencies]` in `crates/fava-signer-local/Cargo.toml` (and add `//crates/fava-event-builder:lib` to `rust_library` `deps` in `crates/fava-signer-local/BUILD.bazel`). Note `fava-signer` already depends on `fava-event-builder`, so this adds **zero** new transitive dependencies.
  2. Implement `Encryptor for LocalSigner` delegating directly to `Encryptor::encrypt(self as &dyn Signer, peer, plaintext)`.
  3. Split parsing/validation from cryptographic decryption/encryption:
     - `nip04::parse(text)` validates `?iv=`, base64 ciphertext, and 16-byte IV **before** `Nip04::decrypt` calls `shared_x(&self.0, peer)`.
     - `nip44::check_plaintext(plaintext)` validates `(1..=65535).contains(&plaintext.len())` **before** `Nip44::encrypt` calls `shared_x`, `conversation_key`, and `random()?`.
     - `nip44::parse(payload)` validates `!starts_with('#')`, base64 length `132..=87472`, base64 decode, decoded length `99..=65603`, and `data[0] == 2` **before** `Nip44::decrypt` calls `shared_x` and `conversation_key`.
  4. Update `Debug for LocalSigner` (`crates/fava-signer-local/src/lib.rs:30-37`) from `.finish()` to `.finish_non_exhaustive()`, and add a unit test verifying `{signer:?}` prints `public_key` and never leaks private-key hex or `nsec`.
- **Explicitly out of scope (owner-gated)**:
  - `zeroize` buffer wiping and `Keypair::non_secure_erase()` in `fava-signer-local` / `fava-nip49` stay deferred to owner approval (Audit Part 2B #8).
  - Detached OS worker thread naming (`fava-events`, `fava-event-store`) and `fava-uniffi` worker thread count review stay out of Plan `009` to keep this PR tightly scoped.
