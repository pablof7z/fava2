# Contract: Lazy Single-Entity Reads, `SortedQuery`, & `fava-blossom` Sessions

**Crates**: `fava`, `fava-profile`, `fava-blossom`, `fava-simple-groups`
**Feature**: `015-builder-and-lazy-api-consistency`

## 1. `fava` — `SubscribeBuilder::latest`, `LatestQuery<T>`, `LatestSubscription<T>`

```rust
impl SubscribeBuilder {
    /// Turn a subscription builder into a lazy single-entity read tracking the
    /// newest event by `(created_at, id)` and projecting it via `mapper`.
    /// No `Ord` bound on `T`.
    pub fn latest<T: Send + Sync + 'static>(
        self,
        mapper: impl Fn(&Event) -> Option<T> + Send + Sync + 'static,
    ) -> LatestQuery<T>;
}

#[must_use]
pub struct LatestQuery<T> { ... }

impl<T: Send + Sync + 'static> LatestQuery<T> {
    pub fn on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    pub fn only_on_relays(self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    pub fn use_relays(self, use_relays: bool) -> Self;
    pub fn with_session(self, session: impl Into<Session>) -> Self;
    pub fn skip_cache(self) -> Self;
    pub fn close_on_eose(self) -> Self;
    pub fn accepted_staleness(self, staleness: Duration) -> Self;
    pub fn without_accepted_staleness(self) -> Self;
    pub fn groupable(self, groupable: bool) -> Self;

    /// Start the underlying subscription and return its handle.
    pub fn start(self) -> LatestSubscription<T>;
}

pub struct LatestSubscription<T> { ... }

impl<T: Send + Sync + 'static> LatestSubscription<T> {
    /// Live latest projected value. Retains the underlying subscription until
    /// all clones of this `Live` (and views derived from it) are dropped.
    pub fn live(&self) -> Live<Option<T>>;
    pub fn requests(&self) -> Live<Arc<[RelayRequest]>>;
    pub fn backfill(&self) -> Live<Backfill>;
    pub fn close(&self);
    pub fn stop(&self);
}
```

### Ordering & Deletion Semantics
- Winning event is chosen by maximum `(event.created_at, event.id)` among admitted events where `mapper(&event)` returns `Some(_)`.
- If the currently winning `event.id` appears in `change.removed`, state resets (re-selecting the best remaining held event, or `None` if empty) so deletion markers work cleanly.
- Nothing starts until `.start()` is called.

### `#[must_use]` Coverage
- Add `#[must_use]` on `FavaBuilder`, `LatestQuery`, `LiveQuery`, `SortedQuery`, and `SubscriptionSet` (matching `SubscribeBuilder`, `PublishBuilder`, `QueryBuilder`).

---

## 2. `fava` — `SortedQuery<V>` Chaining Parity

```rust
impl<V: Ord + Clone + Send + Sync + 'static> SortedQuery<V> {
    pub fn on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    pub fn only_on_relays(mut self, relays: impl IntoIterator<Item = RelayUrl>) -> Self;
    pub fn use_relays(mut self, use_relays: bool) -> Self;
    pub fn with_session(mut self, session: impl Into<Session>) -> Self;
    pub fn skip_cache(mut self) -> Self;
    pub fn start(self) -> ValueSubscription<V, Vec<(V, Seen)>>;
}
```

---

## 3. Protocol Crates Migrated from Eager to Lazy `.start()`

### `fava-profile` (`crates/fava-profile/src/lib.rs`, `src/uniffi.rs`)
```rust
pub trait FavaProfile {
    fn profile(&self, key: PublicKey) -> LatestQuery<Profile>;
}
```
- Deletes duplicate `read_profile` reducer.
- `profile_for_edit(fava, key)` calls `fava.profile(key).close_on_eose().start()` and reads `sub.backfill()`, `sub.requests()`, `sub.live()`.
- UniFFI (`crates/fava-profile/src/uniffi.rs`): `uniffi_profile` calls `fava.profile(key).start().live()`, preserving Swift `Fava.profile(_:) -> LiveProfile` for `@Live`.

### `fava-blossom` (`crates/fava-blossom/src/lib.rs`, `server_list.rs`, `src/uniffi.rs`)
```rust
pub trait FavaBlossom {
    fn blossom_servers(&self, author: PublicKey) -> LatestQuery<ServerList>;
    // existing upload/download/list/delete builders unchanged except .with_session(...)
}
```
- Deletes duplicate `subscribe_server_list` reducer.
- `resolve_author_servers` calls `fava.blossom_servers(author).close_on_eose().start()`.
- UniFFI (`crates/fava-blossom/src/uniffi.rs`): `uniffi_blossom_servers` calls `fava.blossom_servers(author).start().live()`, preserving Swift `Fava.blossomServers(for:) -> LiveServerList`.

### `fava-simple-groups` (`crates/fava-simple-groups/src/reads.rs`, `src/uniffi.rs`)
```rust
impl SimpleGroup {
    pub fn metadata(&self, fava: &Fava) -> LatestQuery<SimpleGroupMetadata>;
}
```
- `pub(crate) fn metadata_query(&self, fava: &Fava) -> SortedQuery<SimpleGroupMetadata>` stays intact for `SimpleGroupQueries::with_metadata` (`LiveQuery::bind_first`).
- UniFFI (`crates/fava-simple-groups/src/uniffi.rs`): `uniffi_metadata` calls `self.metadata(fava).start().live()`, preserving Swift `SimpleGroup.metadata(_:) -> LiveSimpleGroupMetadata`.

---

## 4. `fava-blossom` Request Builders — `.with_session(...)`

Replace `.with_signer(Arc<dyn Signer>)` on all four builders:
- `UploadBuilder::with_session(mut self, session: impl Into<Session>) -> Self`
- `DownloadBuilder::with_session(mut self, session: impl Into<Session>) -> Self`
- `ListBuilder::with_session(mut self, session: impl Into<Session>) -> Self`
- `DeleteBuilder::with_session(mut self, session: impl Into<Session>) -> Self`

Callers passing `Arc<dyn Signer>` or `Arc<LocalSigner>` continue to compile via `From<Arc<dyn Signer>>` / `From<Arc<S>> for Session`. Passing `Session::ReadOnly` fails with `BlossomError::Auth(SignError::NoSigner)` only when signing is actually needed.
