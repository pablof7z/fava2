# Feature Specification: Reactivity, Facade State Unification, and Local Crypto/FS Store Hygiene

- **Feature Branch**: `009-fava-reactivity-and-facade-hygiene`
- **Created**: 2026-12-01
- **Status**: Draft
- **Audit Source**: [NMP vs `fava2` Verified Architectural Audit](../../docs/notes/nmp-audit/README.md) (Plan `009`)
- **Primary Specs**: [Fava](../../docs/specs/fava.md) (A5, A11, A42, A43), [Observations](../../docs/specs/observations.md), [Signer](../../docs/specs/signer.md)

## Problem & Goal

Seven small, verified bugs and ergonomic gaps span `fava`, `fava-observations`, `fava-subscriptions`, `fava-encryption-store-fs`, and `fava-signer-local`:

1. **`NestedQueries::sweep` leaks detached nested subscriptions when a caller holds a `LiveQuery` clone (`fava`)**: `NestedQueries::sweep()` (`crates/fava/src/live_query.rs:604-636`) only stops a nested query when `entry.node.strong_count() == 0`. If the app keeps any clone of a `LiveQuery` handle after rebinding a `Filter` field away from it, `strong_count() >= 1`, so the detached nested `Subscription` stays open indefinitely — and dropping the clone later never triggers `sweep()`.
2. **`Anchor::of` misses empty `ids`/`authors`/`kinds` filters (`fava-observations`)**: `Anchor::of` (`crates/fava-observations/src/routing.rs:25-52`) checks only `filter.generic_tags.values().any(BTreeSet::is_empty)` instead of `filter.matches_nothing()`. Any filter with `authors: Some([])`, `ids: Some([])`, or `kinds: Some([])` (for example, `Filter::new().kinds(1).authors(fava.current_pubkey())` while logged out) skips the empty anchor and falls through to `Anchor::Kinds` or `Anchor::Broad`, pulling and rejecting the observation on every matching event.
3. **`Subscription::requests()` hides nested query relay requests (`fava`)**: `Subscription::requests()` (`crates/fava/src/lib.rs:1044-1050`) returns only `self.owner.demand.requests()`, hiding relay requests opened by `LiveQuery` fields even though `NestedQueries::request_view()` already exists for `ValueSubscription::requests()`.
4. **Post-construction `Fava` state splits across clones and routers (`fava`, `fava-subscriptions`)**: `subscriptions`, `publications`, and `encryption_store` sit beside `Arc<Inner>` on `Fava` (`crates/fava/src/lib.rs:152-157`), and `FavaSubscriptions::with_recent_check_capacity` (`crates/fava-subscriptions/src/lib.rs:527-530`) allocates a brand-new `Arc<Checks>`. Calling `with_encryption_store` or `with_recent_check_capacity` silently diverges from routers built during `Fava::new` and any earlier `fava.clone()`, contradicting `docs/specs/fava.md:1475` (A5). Moving all shared state inside `Arc<Inner>` and resizing `Checks` in place unifies all clones and prepares `Fava` cleanly for weak router handles in Plan `006`.
5. **Same-process `.partial` filename race in `fava-encryption-store-fs`**: `write()` (`crates/encryption-store/fs/src/lib.rs:55-60`) uses `<hash>.<pid>.partial` without a per-write sequence counter. Concurrent `Fava::decrypt`/`Fava::encrypt` tasks for the same `(reader, peer, ciphertext)` collide on the same temp file, risking a truncated `<hash>.raw` cached permanently.
6. **`fava-signer-local` missing `Encryptor` impl, eager ECDH before framing checks, and untested `Debug` redaction**: `LocalSigner` implements `Signer` but not `Encryptor`, so `draft.encrypt(&local_signer)` fails to compile without manual `&dyn Signer` coercion; `Nip04::decrypt`, `Nip44::encrypt`, and `Nip44::decrypt` run secp256k1 ECDH + HKDF (+ OS `getrandom`) before cheap framing/length/version checks; `Debug` uses `.finish()` instead of `.finish_non_exhaustive()` with no redaction test. (`zeroize` buffer wiping stays explicitly **out of scope** and owner-gated per Audit Part 2B #8.)
7. **Facade re-exports, `#[must_use]`, `docs/specs/fava.md` A43 cycle claim, and doc typos (`fava`)**: `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, and `StoreFailure` appear in `Fava`'s public signatures but are private imports (`docs/specs/fava.md:1506`, A11); lazy `LiveQuery`, `SortedQuery`, and `SubscriptionSet` omit `#[must_use]`; `PreparedRouter::new` falsely says `fava.router::<R>()` panics (it returns `None`); `Fava::subscriptions_open` has a broken rustdoc link ``[`relays`](Self::relays)``; and `docs/specs/fava.md:954-955` (A43) falsely claims a self-referential `Filter -> LiveQuery -> Filter` cycle *"holds"* when it actually stack-overflows synchronously at `start()`.

This feature resolves all seven items in one pragmatically small, independently landable PR with zero unapproved dependencies or owner-gated changes.

## User Scenarios & Testing

### User Story 1 — Rebinding a Filter Stops Detached Nested Queries Even When Cloned (Priority: P1)

An app creates a reusable `LiveQuery` (such as a follows query), keeps a handle to it in UI state, binds it into a `Filter::authors(...)` on an active `Subscription`, and later rebinds `filter.authors([static_pubkey])`. The detached nested subscription closes and stops immediately even though the caller still holds a clone of the `LiveQuery`.

**Why this priority**: Prevents silent relay-request and observation leaks whenever apps keep `LiveQuery` values in structs or variables across filter rebinds.

**Independent Test**: Keep a clone `let held = query.clone();` in scope while binding `query` to a `Filter`, start an outer `Subscription`, rebind `filter.authors([other])`, and assert the nested subscription's relay request closes and `fava.subscriptions_open()` drops while `held` is still alive; also verify that sharing `query` across two fields (`authors` and `pubkeys`) keeps it alive when only one field rebinds and stops it when both rebind.

**Acceptance Scenarios**:

1. **Given** an active `Subscription` whose `Filter` binds a `LiveQuery` while the caller also retains a clone of that `LiveQuery`, **When** the `Filter` field is rebound to another value, **Then** the detached nested subscription stops and its relay demand closes immediately.
2. **Given** one `LiveQuery` bound into two fields (or two filters) of the same `Subscription`, **When** only one field is rebound away, **Then** the nested subscription remains open and is not restarted; **When** the second field is also rebound away, **Then** the nested subscription stops immediately.
3. **Given** a `LiveQuery` started standalone via `query.start()` (`ValueSubscription`), **When** no filter rebind occurs, **Then** it remains active until `stop()` or drop.

---

### User Story 2 — Empty Filter Fields Short-Circuit Routing Index (Priority: P1)

An app subscribes to `Filter::new().kinds(KIND_TEXT_NOTE).authors(fava.current_pubkey())` while logged out (`authors: Some([])`). `fava-observations` places the filter in `Anchor::Empty` rather than `Anchor::Kinds([1])` or `Anchor::Broad`, so incoming kind-1 events never pull or evaluate that observation until a key is logged in.

**Why this priority**: Eliminates wasted candidate scans on every arriving event for logged-out or cold-start subscriptions.

**Independent Test**: Construct filters with empty `ids: Some([])`, empty `authors: Some([])`, empty `kinds: Some([])`, and empty generic tags in `fava-observations` routing unit tests; verify `Anchor::of` returns `Anchor::Empty` for all four and `Index::candidates` returns empty on matching events.

**Acceptance Scenarios**:

1. **Given** a `FilterSnapshot` where `ids`, `authors`, `kinds`, or any generic tag set is `Some(empty)`, **When** `Anchor::of` classifies it, **Then** it returns `Anchor::Empty`.
2. **Given** a non-empty filter, **When** `Anchor::of` classifies it, **Then** existing anchor priority (`Ids > Authors > smallest Tag > Kinds > Broad`) is preserved unchanged.

---

### User Story 3 — `Subscription::requests()` Exposes Nested Relay Demand (Priority: P1)

An app inspects `subscription.requests()` on an outer subscription whose filter references a `LiveQuery` (such as follows or follows-of-follows) and sees both the outer subscription's relay requests and the nested queries' relay requests live in one view.

**Why this priority**: Apps use `subscription.requests()` to show connection/EOSE/error status; hiding nested queries leaves users blind while waiting on prerequisite queries (e.g., kind-3 follows before kind-1 notes).

**Independent Test**: Start an outer `Subscription` whose `Filter::authors` uses a `LiveQuery` targeting relay `A` while the outer subscription targets relay `B`; assert `subscription.requests()` contains relay `A`'s request (and both `A` and `B` once `B` opens), updates when the filter rebinds away from the nested query, preserves `ptr_eq` caching across calls without leaking `SubscriptionOwner` on drop, and surfaces multi-hop nested queries transitively.

**Acceptance Scenarios**:

1. **Given** a `Subscription` with a `LiveQuery` in its filter, **When** the caller reads `subscription.requests()`, **Then** it sees the outer `RelayRequest`s together with the active nested queries' `RelayRequest`s (transitively across multi-hop nested queries).
2. **Given** a `Subscription` whose `Filter` rebinds away from a `LiveQuery`, **When** the nested query stops, **Then** its requests disappear from `subscription.requests()`.
3. **Given** a `Subscription` started via `start_closed()` capturing an ancestor `StartedSubscriptionSet`, **When** the caller reads `child.requests()`, **Then** it remains empty (captured ancestor queries remain owned by the ancestor, not `child.owner.nested`).
4. **Given** a `Subscription` dropped after calling `subscription.requests()`, **When** the returned `Live` is also dropped, **Then** `SubscriptionOwner` drops cleanly with no reference cycle.

---

### User Story 4 — Shared `Fava` State Across Clones and Routers (Priority: P2)

An app constructs `Fava::new(...)` (which clones `&Fava` into routers such as `OutboxRouter`), then calls `.with_encryption_store(store)` and/or `.with_recent_check_capacity(cap)`. Every clone of `Fava` — including clones taken before those calls and routers built inside `Fava::new` — observes the same encryption store and the same resized recent-check cache.

**Why this priority**: Fulfils `docs/specs/fava.md` A5 and establishes the single `Arc<Inner>` layout needed by Plan `006` to break the `OutboxRouter` reference cycle.

**Independent Test**: Clone `Fava` before calling `with_encryption_store` and `with_recent_check_capacity`; verify decrypting/encrypting on the original clone hits the newly installed encryption store, and verify recent-check capacity changes apply to subscriptions opened via the earlier clone.

**Acceptance Scenarios**:

1. **Given** `let clone = fava.clone();` followed by `let fava = fava.with_encryption_store(store);`, **When** `clone.decrypt(&event)` or `clone.encrypt(peer, text)` runs, **Then** it reads from and records into `store`.
2. **Given** `let clone = fava.clone();` followed by `let fava = fava.with_recent_check_capacity(cap);`, **When** subscriptions run through `clone`, **Then** they share the same `Checks` instance resized in place to `cap`.

---

### User Story 5 — Race-Free `fava-encryption-store-fs` Writes (Priority: P1)

Multiple Tokio tasks concurrently call `Fava::decrypt` / `Fava::encrypt` for the same `(reader, peer, ciphertext)` against `FsEncryptionStore`. Every concurrent write uses a unique `<hash>.<pid>.<seq>.partial` temp file and removes it on error, so concurrent writes never truncate each other's temp file before `fs::rename`.

**Why this priority**: Eliminates a real data-corruption race that could permanently cache an empty/truncated `.raw` plaintext on disk.

**Independent Test**: Spawn parallel threads calling `FsEncryptionStore::record` and `FsEncryptionStore::plaintext` on the same `(reader, peer, ciphertext)` key; assert every `Some(text)` matches the full plaintext and zero `.partial` files remain after completion.

**Acceptance Scenarios**:

1. **Given** concurrent `record()` calls for the same `(reader, peer, ciphertext)` within one process, **When** they write simultaneously, **Then** each writes to a distinct `<hash>.<pid>.<seq>.partial` file before `fs::rename`, never corrupting `<hash>.raw`.
2. **Given** a write or rename failure (for example, read-only or invalid path), **When** `write()` fails, **Then** any created `.partial` file is removed.

---

### User Story 6 — `fava-signer-local` Ergonomics, Fast-Fail Framing, and `Debug` Redaction (Priority: P2)

A Rust caller passes `&local_signer` directly into `draft.encrypt(&local_signer)` without manual `&dyn Signer` coercion; malformed NIP-04/NIP-44 inputs fail before performing secp256k1 ECDH, HKDF, or OS RNG calls; and `Debug` formatting uses `.finish_non_exhaustive()` with an explicit test confirming private-key hex is never emitted.

**Why this priority**: Removes a recurring ergonomic papercut, avoids unnecessary elliptic-curve/RNG work on malformed inputs, and locks in key-redaction coverage without introducing unapproved `zeroize` dependencies.

**Acceptance Scenarios**:

1. **Given** a `LocalSigner` and a `Draft` with encrypted content, **When** the caller writes `draft.encrypt(&local_signer).await`, **Then** it compiles and encrypts using `LocalSigner`'s NIP-44 implementation.
2. **Given** an invalid peer key (`[0xff; 32]`, not on secp256k1) paired with malformed NIP-04 ciphertext (missing `?iv=`), out-of-range NIP-44 plaintext (`""` or `> 65535` bytes), or malformed NIP-44 ciphertext (wrong version / bad length / invalid base64), **When** `encrypt`/`decrypt` runs, **Then** it fails with the framing/length error (proving framing checks ran before `shared_x` ECDH).
3. **Given** a `LocalSigner`, **When** formatted with `{:?}`, **Then** the output includes `public_key`, ends with `..` (non-exhaustive), and contains neither the raw private-key hex nor `nsec`.

---

### User Story 7 — `fava` Re-Exports, `#[must_use]`, and Spec/Doc Alignment (Priority: P3)

Apps import `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, and `StoreFailure` directly from `fava` alongside `Fava`; unused `LiveQuery`, `SortedQuery`, and `SubscriptionSet` values emit a compiler warning; and `fava` rustdoc plus `docs/specs/fava.md` A43 accurately describe actual behavior.

**Acceptance Scenarios**:

1. **Given** a consumer crate depending on `fava`, **When** it imports `fava::{EventBuilder, PublicationId, PublicationState, PublishError, StoreFailure}`, **Then** it compiles cleanly.
2. **Given** `LiveQuery`, `SortedQuery`, and `SubscriptionSet`, **When** returned and discarded, **Then** `rustc` emits an unused `#[must_use]` warning.
3. **Given** `cargo doc` / `rustdoc` on `fava`, **Then** zero broken intra-doc links occur (`Self::pool` replaces `Self::relays`), `PreparedRouter::new` accurately documents `None`, and `docs/specs/fava.md` A43 accurately documents that cyclic `Filter -> LiveQuery -> Filter` graphs are unsupported and overflow the stack at `start()` rather than holding.

---

### Edge Cases

- **Multi-field & multi-filter sharing of a `LiveQuery`**: Rebinding one field while another field on the same filter (or a second filter in the same `Subscription`) still references the `LiveQuery` must keep its active count `>= 1` and not stop/restart it.
- **Address reuse (ABA) in `NestedQueries::held`**: Keep `entry.node.strong_count() > 0` check in `held()` alongside active-slot refcounting so a newly allocated `Node` at a freed pointer address can never falsely hit an old entry.
- **No strong self-cycle in cached `SubscriptionOwner::request_view`**: Caching the combined request view in `OnceLock` on `SubscriptionOwner` must hold only `Weak` or non-owning `Live` inputs so dropping `Subscription` (and any returned `requests()` `Live`) drops `SubscriptionOwner` and closes relay demand.
- **No `zeroize` in Plan `009`**: Memory wiping (`zeroize` crate / `Keypair::non_secure_erase`) remains deferred to owner decision (Audit Part 2B #8).
- **No OS thread-naming or `fava-uniffi` worker-cap changes in Plan `009`**: Kept out of this PR to keep `009` narrowly focused on reactivity, facade state, and local crypto/fs store hygiene.

## Requirements

### Functional Requirements

- **FR-001**: Replace `NestedQueries::sweep`'s sole reliance on `entry.node.strong_count() == 0` with per-operation active-slot refcounting so `Filter::under` tracks active `LiveQuery` keys per evaluation and `sweep()` stops every entry with `active == 0` (or `node.strong_count() == 0`), even when external clones of the `LiveQuery` remain alive.
- **FR-002**: Update `Anchor::of` in `fava-observations` (`crates/fava-observations/src/routing.rs:26`) to check `if filter.matches_nothing() { return Self::Empty; }`.
- **FR-003**: Update `Subscription::requests()` (`crates/fava/src/lib.rs:1044-1050`) to combine `self.owner.demand.requests()` with `self.owner.nested.request_view()` through a cached non-owning `SubscriptionOwner::request_view()` (`OnceLock`), with `NestedQueries::request_view()` reading `subscription.owner.request_view()` so multi-hop nested queries surface transitively without strong ownership cycles.
- **FR-004**: Move `subscriptions`, `publications`, and `encryption_store` (`Mutex<Option<Arc<dyn EncryptionStore>>>` or `RwLock`) inside `fava::Inner` so `Fava` holds only `inner: Arc<Inner>`; update `FavaSubscriptions::with_recent_check_capacity` to resize `Checks`'s `Mutex<LruCache<CheckKey, Instant>>` in place via `LruCache::resize(capacity)`.
- **FR-005**: Update `fava-encryption-store-fs` (`crates/encryption-store/fs/src/lib.rs:55-60`) to suffix temp files with `<pid>.<seq>.partial` using a process-wide `AtomicU64` and remove `&partial` on write/rename failure.
- **FR-006**: Promote `fava-event-builder` to a normal dependency of `fava-signer-local` (already a transitive dependency of `fava-signer`), implement `Encryptor for LocalSigner`, run cheap NIP-04/NIP-44 framing and length checks before `shared_x` / HKDF / `getrandom`, switch `Debug for LocalSigner` to `.finish_non_exhaustive()`, and add a unit test asserting private-key redaction. Do **not** add `zeroize`.
- **FR-007**: Re-export `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, and `StoreFailure` from `fava`; add `#[must_use]` to `LiveQuery`, `SortedQuery`, and `SubscriptionSet`; fix doc comments in `crates/fava/src/lib.rs` (`PreparedRouter::new`, `subscriptions_open`, `with_recent_check_capacity`, `with_encryption_store`); and reconcile `docs/specs/fava.md:954-955` (A43) to accurately state that cyclic `Filter -> LiveQuery -> Filter` graphs are unsupported and overflow the stack at `start()`.

## Success Criteria

- **SC-001**: Rebinding a `Filter` field away from a cloned `LiveQuery` immediately stops its nested subscription and closes its relay request while the caller's clone remains alive; multi-field sharing keeps the nested query alive until its last active slot rebinds.
- **SC-002**: `Anchor::of` maps empty `ids`, `authors`, `kinds`, and generic tags to `Anchor::Empty` with unit tests proving zero candidate hits on incoming events.
- **SC-003**: `Subscription::requests()` exposes direct and transitive multi-hop nested requests, maintains stable `ptr_eq`, leaves `start_closed()` captured ancestors excluded, and drops cleanly with no `SubscriptionOwner` leak.
- **SC-004**: `Fava::with_encryption_store` and `Fava::with_recent_check_capacity` take effect on all clones of `Fava` (including earlier clones and routers constructed in `Fava::new`).
- **SC-005**: Multi-threaded concurrent writes/reads on the same key in `fava-encryption-store-fs` produce zero corruption and zero leftover `.partial` files.
- **SC-006**: `draft.encrypt(&local_signer)` compiles; malformed NIP-04/NIP-44 inputs paired with an invalid peer key fail on framing/length checks before ECDH; and `LocalSigner`'s `Debug` redaction test passes.
- **SC-007**: All workspace tests and rustdoc builds pass with zero warnings and zero broken intra-doc links.
