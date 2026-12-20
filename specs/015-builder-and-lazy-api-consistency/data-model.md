# Data Model: Builder & Lazy API Consistency

**Feature**: `015-builder-and-lazy-api-consistency`
**Date**: 2026-12-02

## 1. Convention Matrix

```mermaid
flowchart LR
    A["API Kind"] --> B["Object construction with options"]
    A --> C["0 or 1 arg plain type / factory"]
    A --> D["Lazy live operation / read"]
    A --> E["One-shot read / HTTP transfer"]
    A --> F["Event draft"]

    B --> B1["Type::builder(req) -> .opt() -> .build()"]
    C --> C1["Type::new(req) / ::open(req) / ::build(req)"]
    D --> D1["fava.verb(req) -> .opt() -> .start()"]
    E --> E1[".get() / .send() / .bytes() / .stream()"]
    F --> F1[".finalize(pubkey) / Into EventBuilder"]
```

## 2. Builder Entities

### `FavaBuilder` (`crates/fava/src/lib.rs`, `uniffi.rs`)

| Field | Type | Default | Notes |
|---|---|---|---|
| `publication_store` | `Arc<dyn PublicationStore>` | Required in `Fava::builder` | Non-generic (`impl<S: PublicationStore + ?Sized> PublicationStore for Arc<S>` already exists), enabling `#[derive(Clone)]` for UniFFI. |
| `event_cache` | `Arc<dyn EventCache>` | Required in `Fava::builder` | Shared event cache. |
| `pool` | `FavaRelayPoolsBuilder` | Required in `Fava::builder` | Pool builder completed with `events.input()` inside `.build()`. |
| `routers` | `Vec<PreparedRouter>` | `Vec::new()` | Set via `.routers(impl IntoIterator<Item = PreparedRouter>)`. |
| `encryption_store` | `Option<Arc<dyn EncryptionStore>>` | `None` | Set via `.encryption_store(impl EncryptionStore)`. Stored immutably on `fava::Inner`. |
| `recent_check_capacity` | `Option<NonZeroUsize>` | `None` (uses `fava-subscriptions` default 100k) | Set via `.recent_check_capacity(NonZeroUsize)`. Forwarded into `FavaSubscriptionsBuilder`. |

*(Future `014-nip42-support` adds `auth_policies: Vec<PreparedAuthPolicy>` + `.auth_policies(...)` here cleanly.)*

#### `fava::Inner` Layout Change
- Move `subscriptions: FavaSubscriptions`, `publications: FavaPublications`, and `encryption_store: Option<Arc<dyn EncryptionStore>>` inside `Inner`, reducing `Fava` to `pub struct Fava { inner: Arc<Inner> }`.
- Zero locks on `encryption_store`; zero clone divergence between `Fava` and routers that clone `&fava`.

#### `FavaBuilder::build(self)` Execution Order
```mermaid
flowchart TD
    S1["1. FavaPublications::open(publication_store)?"] --> S2["2. FavaEvents::new(event_cache) + FavaObservations::new"]
    S2 --> S3["3. Wire publication callbacks + restore_events() + wait settled"]
    S3 --> S4["4. pool.build(input) + FavaSubscriptions::builder(...).recent_check_capacity(...).build()"]
    S4 --> S5["5. Construct Fava with immutable Inner (including encryption_store)"]
    S5 --> S6["6. Evaluate PreparedRouter closures with &fava + routing.install(routers)"]
    S6 --> S7["7. publications.start_delivery(routing, relay_for)"]
    S7 --> S8["8. Return Ok(fava)"]
```

### `FavaSubscriptionsBuilder` (`crates/fava-subscriptions/src/lib.rs`)

| Field | Type | Default |
|---|---|---|
| `routing` | `FavaRouting` | Required in `FavaSubscriptions::builder` |
| `relay_for` | `Arc<RelayFor>` | Required in `FavaSubscriptions::builder` |
| `settled` | `EventSettledCallback` | Required in `FavaSubscriptions::builder` |
| `recent_check_capacity` | `NonZeroUsize` | `DEFAULT_RECENT_CHECK_CAPACITY` (100,000) |

Replaces `FavaSubscriptions::new` + `FavaSubscriptions::with_recent_check_capacity`.

### `RelayBuilder` (`crates/fava-relay/src/relay.rs`)

| Field | Type | Default |
|---|---|---|
| `relay` | `RelayUrl` | Required in `Relay::builder` |
| `transport` | `Arc<dyn Transport>` | Required in `Relay::builder` |
| `input` | `EventInput` | Required in `Relay::builder` |
| `req_debounce` | `Duration` | `DEFAULT_REQ_DEBOUNCE` |

Replaces `Relay::new` + `Relay::with_req_debounce`. *(Future `014-nip42-support` adds `.auth_policies(...)` here.)*

### `OutboxRouterBuilder` (`crates/routers/outbox/src/lib.rs`, `uniffi.rs`)

| Field | Type | Default |
|---|---|---|
| `indexers` | `Vec<RelayUrl>` | Required in `OutboxRouter::builder` |
| `author_max_write_relays` | `Option<usize>` | `None` (unlimited, matching current default) |

Terminal `.build(self) -> PreparedRouter` applies `author_max_write_relays` inside the `PreparedRouter` closure before `Fava` calls `publications.start_delivery(...)`. Live runtime mutators (`add`, `remove`, `set`, `set_author_max_write_relays`) remain on the installed `OutboxRouter`.

### `FallbackRouter::build` (`crates/routers/fallback/src/lib.rs`)

- Updated from `FallbackRouter::build() -> PreparedRouter` to `FallbackRouter::build(relays: impl IntoIterator<Item = RelayUrl>) -> PreparedRouter`.
- Seeds initial relays inside the `PreparedRouter` closure before delivery starts; matches `AppRouter::build(relays)` and UniFFI `fallbackRouter(relays:)`.

## 3. Lazy Single-Entity Read Entities (`fava`)

### `LatestQuery<T>` (`crates/fava/src/latest_query.rs`)

`#[must_use]` lazy builder returned by `SubscribeBuilder::latest(mapper)`.

| Field | Type | Role |
|---|---|---|
| `builder` | `SubscribeBuilder` | Underlying lazy subscription configuration (filters, scope, relays, staleness, cache, `close_on_eose`). |
| `mapper` | `Arc<dyn Fn(&Event) -> Option<T> + Send + Sync>` | Projects the winning newest `Event` into `T` (no `Ord` bound on `T`). |

### `LatestSubscription<T>` (`crates/fava/src/latest_query.rs`)

Returned by `LatestQuery::start(self)`.

| Field | Type | Role |
|---|---|---|
| `subscription` | `Arc<Subscription>` | Underlying active subscription (`close`, `stop`, `requests`, `backfill`). |
| `live` | `Live<Option<T>>` | Derived from newest `Arc<Event>` ordered by `(event.created_at, event.id)` (cleared if winning id appears in `change.removed`), retaining `Arc<Subscription>` via `Live::keep_alive`. |

Lifetime rule (identical to `ValueSubscription`):
- Dropping `LatestSubscription<T>` keeps the subscription running while any clone of `.live()` (or view derived from it) is held.
- Calling `.close()` releases relay demand while keeping cache observation alive; `.stop()` stops both immediately.

## 4. `fava-blossom` Session Alignment

- `UploadBuilder`, `DownloadBuilder`, `ListBuilder`, and `DeleteBuilder` replace `signer: Option<Arc<dyn Signer>>` + `.with_signer(...)` with `session: Option<Session>` + `.with_session(impl Into<Session>)`.
- `auth::sign_auth_header` checks `session` → `Session::Signer(s)` signs normally, `Session::ReadOnly(_)` returns `BlossomError::Auth(SignError::NoSigner)` (matching `Fava::sign`).

## 5. Persistence & Schema Impact

None. Zero storage format or database schema changes.
