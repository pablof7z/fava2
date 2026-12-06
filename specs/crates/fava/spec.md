# Feature Specification: `fava`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava` (the thin assembly facade crate at `crates/fava`), recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, cross-checked against `docs/specs/fava.md`, `docs/specs/verification.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava` is the thin assembly facade that constructs and connects the fava2 domain owners (`fava-events`, `fava-observations`, `fava-publications`, `fava-routing`, `fava-subscriptions`, and `fava-relay-pools`), manages the live logged-in session, hosts the app-facing live `Filter` and composable `LiveQuery<V>` surface, delegates signing/encryption/decryption with optional decrypt-once caching, and exposes one single entry point for queries, subscriptions, and publications.

- **Owns**:
  - Single-step assembly via `Fava::builder(publication_store, event_cache, pool)` chaining optional `.routers(...)`, `.auth_policies(...)` (with `AuthContext`, `PreparedAuthPolicy`, and `AcceptUserRelays` resolving the logged-in signer solely from `AuthContext::session()`), `.encryption_store(...)`, and `.recent_check_capacity(...)` and finishing in `.build()?`, with ordered `PreparedRouter` recipes receiving `&RouterContext`, installing routers before starting restored and new publication delivery last, and exposing `Fava::router::<R>()`, `Fava::pool()`, `Fava::check_connections()` (and UniFFI `Fava.checkConnections()`), and `Fava::subscriptions_open()`.
  - Live session state (`log_in`, `log_out`, `current_pubkey() -> Live<Option<PublicKey>>`, `can_sign() -> Live<bool>`), including binding a logged-in signer to restored unsigned publications for that author without revoking already-bound publications on `log_out()`.
  - One-shot local cache reads via `fava.query(filters).only_on_relays(...).get()`, evaluating plain, mutable, and nested `LiveQuery` filters locally with zero relay work.
  - Live mutable `Filter` handles (`kinds`, `authors`, `ids`, `events`, `pubkeys`, `hashtags`, `identifier`, `coordinates`, `custom_tags`, `since`, `until`, `limit`), mixed value lists, reactive `LiveQuery<V>` composition (`SubscribeBuilder::flat_map`, `LiveQuery::without`, `LiveQuery::intersect`, `LiveQuery::union`, `LiveQuery::flat_map`, `LiveQuery::intersect_by`, `LiveQuery::bind_first`, `LiveQuery::sorted(By::Count | By::Newest | By::Oldest)` with forwarded relay/session/cache setters on `SortedQuery<V>` normalizing `with_session` to `Session::ReadOnly` so live queries retain no signers, `SubscriptionSet`), and lazy single-entity reads (`SubscribeBuilder::latest` -> `LatestQuery<T>` -> `LatestSubscription<T>`, no `Ord` bound on `T`), including outer-to-inner setting inheritance and meeting-point consistency across account switches.
  - Delegated signing and crypto (`sign`, `encrypt`, `decrypt`, `impl Encryptor for Fava`) with optional `FavaBuilder::encryption_store(...)` decrypt-once caching keyed per account.
  - Explicit subscription teardown distinguishing `Subscription::close()` (releases relay REQs while keeping cache observation alive) from `Subscription::stop()` (releases relay REQs and ends observation) and drop teardown, propagated to nested queries.
  - Single-door `publish(impl Into<Publishable>)` forwarding directly to `fava-publications` without knowing about protocol crates or encryption, plus `publication(id)` and `stop_publication(id)`.
- **Does NOT own**:
  - Protocol semantics or domain event kinds (`fava-follows`, `fava-simple-groups`, `fava-nip51`, `fava-profile`, `fava-blossom`, `fava-napplets` each depend on `fava`, never the reverse).
  - Event verification, deduplication, replacement, NIP-09 deletion, NIP-40 expiry, or event storage (`fava-events`, `fava-event-store`).
  - Relay wire framing, REQ grouping/refcounting, reconnects, NIP-11 relay documents, or NIP-42 AUTH (`fava-relay`, `fava-relay-pools`).
  - Per-relay routing algorithms, recent-check staleness internals, or `close_on_eose` wire mechanics (`fava-routing`, `fava-subscriptions`, router crates).
  - Publication persistence, retry/give-up policy, or delivery state machines (`fava-publications`, publication-store adapters).
  - Account registries, key/session persistence, shutdown machinery, feed pagination, or aggregate diagnostics snapshots (`fava-feed`, app layer).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-26 01:20 | Codex `019f9bfc` (`docs/specs/fava.md` L14) | `nmp` | Protocol concerns (e.g. `groupMessageIntent`) stay in their protocol crate and out of the entry point. |
| 2026-08-12 11:08 | Codex `019ff067` (`docs/specs/fava.md` L19) | `nmp` | Configure routing at engine construction in app terms without leaking NIP numbers. |
| 2026-08-17 16:38–17:12 | Claude `7a5b9745` (`docs/specs/fava.md` L31–38) | `nmp` | Reject growing engine responsibilities; keep responsibilities split into bounded crates. |
| 2026-08-29 19:06 | `digdig` `1899/transcript^485` | `fava-old` | `fava` must never know protocol crates (e.g. `fava-simple-groups`) exist or register shipped materializers. |
| 2026-09-03 20:32 | `digdig` `1153/transcript^137` | `fava-new` | `fava` is an awful place to put ownership; it must remain thin composition, never a god object. |
| 2026-09-06 13:22 | `digdig` `1166/transcript^31`, `^127` | `fava-new` | Remove account/session persistence stores (`fava-accounts-redb`); apps own saving/loading accounts. |
| 2026-09-10 08:21 | `digdig` `1182/transcript^67` | `fava-new` | `fava` does not orchestrate or translate between owners; `fava.publish()` calls `fava-publications` directly. |
| 2026-09-10 20:08 | Claude `d79e31a4` (`docs/specs/fava.md` L189) | `fava-new` | Relay operations (such as NIP-11) live on `Relay`, not on `Fava`. |
| 2026-10-16 09:36 | `digdig` `2716/transcript^6074` | `fava-new` | Ban `shutdown` machinery completely as YAGNI; `Fava` stays `Clone` with no shutdown lifecycle. |
| 2026-10-17 10:45–12:48 | Codex `01a14395` (`docs/EXPLICIT_REQUIREMENTS.md` L3118) | `fava-new` | `fava` assembles the event-flow owners with synchronous handoff and a required event cache. |
| 2026-10-20 07:12 | `digdig` `48271/transcript^127` | `fava-new` | Support one-shot cache queries (`fava.query(...).get()`) without opening a live observation or relay demand. |
| 2026-10-28 08:21 | `digdig` `48802/transcript^9` | `fava-new` | Drop `fava-accounts` registry/waiting; `fava` holds the default session (`log_in`/`log_out`), scopes take signers directly. |
| 2026-10-28 12:58–13:00 | `digdig` `48804/transcript^164`, `^179` | `fava-new` | Explicit `Subscription::close()` (release relay REQs, keep local observation) and `Subscription::stop()` (release both). |
| 2026-11-02 07:22 | `digdig` `49079/transcript^342` | `fava-new` | Reject cache-specific/aggregate diagnostics structs; allow peeking at total events, connections/subscriptions, and known relays on their owners. |
| 2026-11-02 09:07–16:33 | `digdig` `48994/transcript^164`, `^419`, `^511`, `^550` | `fava-new` | `Fava::new` stops taking signers; live `current_pubkey` replaces scoped-only identity; whole `Filter` is live and mutable; no app-wide relay defaults (job of routers). |
| 2026-11-03 12:18 | `digdig` `48999/transcript^82`, `^224` | `fava-new` | Apps see only `Filter` (no `FilterSnapshot`/`FilterInput::live`); plain values can still be mutated later (`filter.kinds(...)`). |
| 2026-11-03–04 | `digdig` `49094/transcript^1169`, `^1226`, `^1327`, `^1722`, `^4066`, `^4128` | `fava-new` | Primitive-level reactive nested `LiveQuery` (`flat_map`, `without`, `intersect`), mixed lists, plain `u16` kinds, `.flat_map(f).sorted(By::Count|Newest|Oldest)` with counts/timestamps, and meeting-point consistency on account switches. |
| 2026-11-04 16:11–16:29 | `digdig` `50706/transcript^1447`, `^1467`, `^1501`, `^1543` | `fava-new` | `Fava::new` takes required ordered router list (`PreparedRouter`), installs routers, and starts restored + new publication delivery last. |
| 2026-11-05–06 | `digdig` `49962/transcript^491`, `^890`, `^915`, `^955`, `^962` | `fava-new` | Single-door `fava.publish(draft)` knows nothing of protocol drafts or encryption (`EventBuilder` refuses unencrypted content); `fava.encrypt`/`fava.decrypt` check optional `EncryptionStore` for decrypt-once caching. |
| 2026-11-09 10:49 | `digdig` `50752/transcript^222` (`docs/specs/verification.md` L689) | `fava-new` | Do not let `fava` absorb behaviors that belong in their specific crates. |
| 2026-11-09 15:39–15:40 | `digdig` `50739/transcript^1668`, `^1926`, `^1939` | `fava-new` | Generic reactive `LiveQuery` composition (`union` for OR selection, `intersect_by`, `bind_first`) without protocol knowledge in `fava`. |
| 2026-12-02 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava`, "Builder consistency") | `fava-new` | Replace positional `Fava::new` and post-construction `with_*` mutators with `Fava::builder(store, cache, pool).routers(...).encryption_store(...).recent_check_capacity(...).build()?` and unify builder conventions across `fava-relay`, `fava-subscriptions`, `fava-router-outbox`, and `fava-router-fallback`. |
| 2026-12-03 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava-relay and fava-relay-pools`) | `fava-new` | Confirmed Option A: expose `Fava::check_connections(&self)` and UniFFI `Fava.checkConnections()` delegating directly to `FavaRelayPools::check_connections(&self)`. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and owned by `fava` itself are encoded in the executable BDD suite (`crates/fava/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Assemble `Fava` with ordered routers and manage the live session (Priority: P1)

An app builds `Fava` via `Fava::builder(publication_store, event_cache, pool).routers(routers).build()?` with ordered `PreparedRouter` recipes (each receiving `&Fava` as it is constructed), retrieves installed routers via `Fava::router::<R>()`, sees restored publications begin delivery only after routers are installed, and drives the live session via `log_in` / `log_out` / `current_pubkey` / `can_sign`.

**Why this priority**: Assembly and live session ownership are the root entry points through which every router, protocol crate, and app operates.

**Independent Test**: Construct `Fava` with ordered `PreparedRouter`s and pre-saved publications in a `PublicationStore`; assert router build order, `router::<R>()` visibility before vs after install, delivery routing of restored publications, live `current_pubkey()` / `can_sign()` transitions across signer login, read-only login, repeat login, and logout, and automatic signer binding of restored unsigned publications on `log_in(signer)`.

**Acceptance Scenarios** (`crates/fava/tests/features/assembly_and_session.feature`):

1. **Given** a publication store holding a pre-signed unfinished note by `alice` and two prepared routers `first` and `second` routing to relay `r1`, **When** `Fava::builder(...).routers([first, second]).build()?` assembles, **Then** the routers build in list order with `&Fava`, `fava.router::<FirstRouter>()` returns `None` inside the build closure and `Some` after construction, and the restored publication delivers to `r1`. *(Maps to `FR-001`)*
2. **Given** a fresh `Fava` instance, **When** nobody is logged in, **Then** `current_pubkey` is none and `can_sign` is false; **When** `alice` logs in with a signer, **Then** `current_pubkey` becomes `alice` and `can_sign` is true; **When** `alice` logs in again with the same signer, **Then** `current_pubkey` does not emit a duplicate change; **When** `bob` logs in read-only with a public key, **Then** `current_pubkey` becomes `bob` and `can_sign` is false; **When** `log_out` is called, **Then** `current_pubkey` becomes none and `can_sign` is false. *(Maps to `FR-002`)*
3. **Given** a publication store holding a restored unsigned note authored by `alice` targeting relay `r1`, **When** `Fava::builder(...).build()?` starts, **Then** the publication waits unsigned for `alice`'s signer; **When** `alice` logs in with her signer, **Then** the restored publication signs and is accepted by `r1`. *(Maps to `FR-001`, `FR-002`)*

---

### User Story 2 - One-shot cache queries, mutable live `Filter`s, and reactive nested `LiveQuery` (Priority: P1)

An app executes one-shot cache reads via `fava.query(...).get()` without opening relay work (including over nested `LiveQuery` fields), mutates a shared `Filter` handle in place while a subscription follows it live, and places a reactive `LiveQuery` inside another filter's field so outer subscription results follow inner list updates and `current_pubkey` switches while inheriting or overriding relay settings.

**Why this priority**: Mutable `Filter` and reactive nested `LiveQuery` are `fava`'s primary read primitives, replacing manual filter recompilation across apps and protocol crates.

**Independent Test**: Seed cached events across relays, run `query().get()` with `only_on_relays` and nested `LiveQuery` fields asserting zero wire `REQ`s, mutate a `Filter`'s `kinds` live on an active subscription, subscribe to kind-1 notes whose `authors` come from a kind-10000 list keyed by `fava.current_pubkey()` across account switches, and verify outer `only_on_relays` inheritance vs inner override.

**Acceptance Scenarios** (`crates/fava/tests/features/query_and_live_filter.feature`):

1. **Given** a `Fava` instance whose cache holds a note from relay `r1` and a note from relay `r2`, **When** `fava.query` runs for kind `1` without relay restriction and with `only_on_relays([r1])`, **Then** the unfiltered query returns both notes, the restricted query returns only `r1`'s note, and zero relay `REQ`s are opened. *(Maps to `FR-003`)*
2. **Given** a `Fava` instance whose cache holds a kind `10000` list by `alice` tagging `bob` and a kind `1` note by `bob`, **When** `fava.query` runs a kind `1` filter whose `authors` is a `LiveQuery` over `alice`'s kind `10000` list chained with `use_relays(true)`, **Then** `query().get()` returns `bob`'s note and opens zero relay `REQ`s. *(Maps to `FR-003`)*
3. **Given** a shared mutable `Filter` initially set to kind `1` and an active subscription observing cached kind `1` and kind `30023` notes, **When** `filter.kinds([1, 30023])` is called in place, **Then** the active subscription receives the kind `30023` note without recreating the subscription. *(Maps to `FR-004`)*
4. **Given** a `Fava` instance whose cache holds `alice`'s kind `10000` list tagging `bob`, `bob`'s kind `10000` list tagging `carol`, and kind `1` notes by `bob` and `carol`, **When** a subscription watches kind `1` notes authored by the `public_keys` of `fava.current_pubkey()`'s kind `10000` list and `alice` logs in, **Then** the subscription delivers `bob`'s note; **When** `bob` logs in, **Then** the subscription switches to `carol`'s note. *(Maps to `FR-005`)*
5. **Given** silent relays `r1` and `r2`, **When** an outer subscription with `only_on_relays([r1])` uses an unpinned nested `LiveQuery`, **Then** the nested query asks `r1`; **When** the nested `LiveQuery` chains `only_on_relays([r2])`, **Then** the nested query asks `r2` while the outer asks `r1`. *(Maps to `FR-005`)*

---

### User Story 3 - Composable `LiveQuery<V>` set operations, sorting with `Seen`, and meeting-point consistency (Priority: P1)

An app composes `LiveQuery` values with `without`, `intersect`, `union`, and `intersect_by`, orders mapped values via `.flat_map(...).sorted(By::Count | By::Newest)` carrying `Seen` event counts and timestamps, and relies on meeting-point gating when two live paths share `current_pubkey` so switching accounts never exposes a stale cross-account mix.

**Why this priority**: Generic set composition, witness-backed sorting, and cross-account meeting-point consistency are the foundation that protocol crates (`fava-follows`, `fava-simple-groups`, feeds) build on without inventing custom query runtimes.

**Independent Test**: Run `without`, `intersect`, `union`, and `intersect_by` on kind-10000/kind-1 test events, verify `By::Count` and `By::Newest` order and `Seen.events` counts on repost/tag events, and switch `log_in` from `alice` to `bob` while `follows.without(mutes)` is active to verify no mixed `(bob_follows \ alice_mutes)` state is ever observed.

**Acceptance Scenarios** (`crates/fava/tests/features/live_query_composition.feature`):

1. **Given** cached lists for `set_a` (`bob`, `carol`), `set_b` (`carol`, `dave`), and `set_c` (`dave`), **When** `LiveQuery` operations `without`, `intersect`, `union`, and `intersect_by` are started, **Then** `set_a.without(set_b)` yields `{bob}`, `set_a.intersect(set_b)` yields `{carol}`, `set_a.union(set_c)` yields `{bob, carol, dave}`, and `set_a.intersect_by([carol], identity)` yields `{carol}`. *(Maps to `FR-006`)*
2. **Given** cached events tagging `bob` twice (at timestamps `100` and `200`) and `carol` once (at timestamp `300`), **When** `.flat_map(public_keys).sorted(By::Count)` and `.sorted(By::Newest)` are started, **Then** `By::Count` orders `bob` (2 events) ahead of `carol` (1 event) and `By::Newest` orders `carol` (newest `300`) ahead of `bob` (newest `200`). *(Maps to `FR-007`)*
3. **Given** cached kind `10000` lists and kind `10001` mute lists for `alice` (follows `bob`, `carol`; mutes `bob`) and `bob` (follows `carol`, `dave`; mutes `carol`), **When** `follows(current_pubkey).without(mutes(current_pubkey))` is started while `alice` is logged in and then `bob` logs in, **Then** every observed snapshot is either `alice`'s consistent set `{carol}` or `bob`'s consistent set `{dave}`, never a cross-account mix. *(Maps to `FR-008`)*

---

### User Story 4 - Delegated signing, decrypt-once `EncryptionStore`, and single-door `publish` (Priority: P1)

An app signs drafts with `fava.sign`, encrypts and decrypts payloads through `fava.encrypt` / `draft.encrypt(&fava)` / `fava.decrypt` backed by an optional `EncryptionStore` so payloads decrypt once and stay readable in read-only mode (isolated per account), and publishes any `EventBuilder` / `Publishable` through `fava.publish(draft).start()` without `fava` knowing about protocol drafts or encryption.

**Why this priority**: Keeping encryption caching on `fava` while keeping `fava.publish` agnostic of draft types and encryption enforces Pablo's strict crate boundary between `fava`, `fava-event-builder`, `fava-nip51`, and `fava-publications`.

**Independent Test**: Call `sign` logged out, read-only, and with a signer; encrypt a payload with `EncryptionStore` attached, decrypt once, switch to a read-only session for the same key and confirm cached decryption succeeds with zero extra signer calls while another account cannot read it; submit an unencrypted `Encrypted` draft to `fava.publish` expecting `PublishError::Build(BuildError::Unencrypted)`, then `draft.encrypt(&fava)` and confirm `fava.publish` delivers and reports via `publication(id)`.

**Acceptance Scenarios** (`crates/fava/tests/features/crypto_and_publish.feature`):

1. **Given** a fresh `Fava` instance, **When** `sign` is called while logged out or logged in read-only as `alice`, **Then** signing fails with `NoSigner`; **When** `alice` logs in with her signer and calls `sign`, **Then** signing returns a signed event authored by `alice`. *(Maps to `FR-009`)*
2. **Given** a `Fava` instance configured with an `EncryptionStore` and an encrypted message from `alice` to `bob`, **When** `bob` decrypts it with his signer, switches to a read-only session for `bob`, and decrypts it again, **Then** the first decrypt uses the signer and caches plaintext, the second decrypt returns the same plaintext with the event untouched and without a signer, empty content decrypts without a signer, and `carol` logged in read-only cannot read `bob`'s cached plaintext. *(Maps to `FR-010`)*
3. **Given** a `Fava` instance logged in as `alice` with relay `r1`, **When** an `EventBuilder` carrying pending `Encrypted` content is passed directly to `fava.publish(draft).only_on_relays([r1]).start()`, **Then** `publish` fails with `Build(Unencrypted)`; **When** `draft.encrypt(&fava)` runs first and `fava.publish(encrypted).only_on_relays([r1]).start()` starts, **Then** `r1` receives and accepts the signed event and `fava.publication(id)` reflects acceptance. *(Maps to `FR-011`)*

---

### User Story 5 - Subscription lifecycle: `close()` vs `stop()` vs drop and `subscriptions_open()` (Priority: P1)

An app explicitly releases relay `REQ`s on a held subscription via `close()` while continuing to observe locally arriving events (still counted by `subscriptions_open()`), ends both relay demand and local observation via `stop()`, or ends both by dropping the `Subscription` and any held `requests()` handle.

**Why this priority**: Pablo explicitly specified the two-stage `close()` vs `stop()` contract on `fava::Subscription` and the `subscriptions_open()` counter so UI widgets can detach network traffic without losing reactive cache views.

**Independent Test**: Open a subscription against a mock relay, hold its `requests()` view, call `close()` asserting wire `CLOSE`, continued `on_change` delivery from local publishes, and `subscriptions_open() == 1`; then call `stop()` asserting no further `on_change` delivery and `subscriptions_open() == 0`; repeat with drop teardown.

**Acceptance Scenarios** (`crates/fava/tests/features/subscription_lifecycle.feature`):

1. **Given** an active subscription on relay `r1` with a held `requests()` handle, **When** `close()` is called, **Then** `r1` receives a wire `CLOSE`, `requests()` becomes empty and closed, `subscriptions_open()` remains `1`, and a newly published matching event still reaches `on_change`. *(Maps to `FR-012`)*
2. **Given** an active subscription on relay `r1`, **When** `stop()` is called, **Then** `r1` receives a wire `CLOSE`, `subscriptions_open()` drops to `0`, a newly published matching event does not reach `on_change`, and calling `close()` or `stop()` again is idempotent. *(Maps to `FR-012`)*
3. **Given** an active subscription on relay `r1` with a held `requests()` handle, **When** both the subscription and its `requests()` handle are dropped, **Then** `r1` receives a wire `CLOSE` and `subscriptions_open()` drops to `0`. *(Maps to `FR-012`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Single-step builder assembly with ordered `PreparedRouter`s and startup order)**: `Fava::builder(publication_store, event_cache, pool)` MUST chain optional `.routers(...)`, `.encryption_store(...)`, and `.recent_check_capacity(...)` and finish in `.build()?`, constructing each `PreparedRouter` in list order with `&Fava` after all builder options are baked into `Arc<Inner>`, installing all routers (`Fava::router::<R>()` returns `None` during build and `Some` after), and starting delivery of restored and new publications last. `Fava` MUST be `Clone` with all owners and `encryption_store` shared via `Arc<Inner>`.
  - Verbatim quotes:
    > "why cant I just fucking do let outbox = OutboxRouter::build([ \"wss://relay1\", \"wss://relay2\" ])
    > let app_relays = AppRelaysRouter::build([ .. ])
    >
    > let fava = Fava::builder(...).routers([ app_relays, outbox ])."
    *(2026-11-04 16:14 UTC, `digdig` `50706/transcript^1467`)*
    > "explicit delivery startup = its correct that start_delivery would attempt restored and newly created publications (tbh, I'm not sure what's the fucking difference between those two things!) -- and yes, I'm saying to call that as one of the last steps of .build(), so fava::builder would create fava, set things up like routers and whatnot, and then call publications.start_delivery()... not sure why this is hard"
    *(2026-11-04 16:11 UTC, `digdig` `50706/transcript^1447`; confirmed `^1543`: "sounds good to me")*

- **FR-002 (Live session management without an account registry)**: `Fava` MUST start logged out, accept a signer or read-only public key via `log_in(session)` and clear it via `log_out()`, expose live `current_pubkey() -> Live<Option<PublicKey>>` (waking only when the key changes) and `can_sign() -> Live<bool>`, and bind a logged-in signer to restored unsigned unfinished publications for that key without taking back already-bound signers on `log_out()`.
  - Verbatim quotes:
    > "I would say most of those responsibilities are YAGNI; I'm not sure if there's a point of having a \"fava-accounts\" concept at all ... fava can be told \"use this signer by default\""
    *(2026-10-28 08:21 UTC, `digdig` `48802/transcript^9`)*
    > "1. I really dislike \"accounts\"
    > 2. yes, fava::new should stop taking signers"
    *(2026-11-02 10:00 UTC, `digdig` `48994/transcript^511`)*
    > "follows = follows(&scope, scope.current_account) // scope.current_account is a live query such that if I change the currently logged-in account it would use that account"
    *(2026-11-02, `docs/specs/fava.md` L511)*

- **FR-003 (One-shot local cache reads via `query().get()`)**: `fava.query(filters).only_on_relays(...).get()` MUST read known cached events matching the filters without opening relay `REQ`s or leaving an open observation, including when a filter contains a `LiveQuery` field (even one chaining `use_relays(true)`).
  - Verbatim quote:
    > "so if an app would want to do a one-shot query of \"what events match this filter\" but it doesn't want to create a live observation, should it use this seed thing as well? or fava-observations? how is that intended to work?"
    *(2026-10-20 07:12 UTC, `digdig` `48271/transcript^127`)*

- **FR-004 (Single mutable live `Filter` handle with plain numeric kinds)**: `fava` MUST expose one `Filter` handle type whose setters (taking plain `u16` kinds, values, `Live`s, `LiveQuery`s, or mixed tuples) mutate the shared filter in place so active subscriptions react without recreating the subscription.
  - Verbatim quotes:
    > "let feed = Feed:new([fava.subscribe(filter)])
    > and later do
    > filter.kinds([1, 30023])"
    *(2026-11-02, `docs/specs/fava.md` L519–523; `digdig` `48999/transcript^112`; cf. `48994/transcript^164`, `48999/transcript^82`, `^224`)*
    > "why do we need this FilterSnapshot thing at all? and FilterInput::live? why are tehre so many *Filter* symbols???"
    *(2026-11-03 12:18 UTC, `digdig` `48999/transcript^224`)*

- **FR-005 (Reactive nested `LiveQuery` and settings inheritance)**: `SubscribeBuilder::flat_map(f)` MUST produce a lazy `LiveQuery<V>` usable directly in any `Filter` field (including driven by `fava.current_pubkey()`), started by the outer operation with outer settings (`session`, `only_on_relays`, `on_relays`, `use_relays`, `skip_cache`) inherited unless overridden by the inner query's own settings.
  - Verbatim quotes:
    > "do we support something like the original idea I had of doing like: fava.subscribe({ kinds:[1], authors: < { kinds:[3], authors: [current_pubkey} > }) where current_pubkey is a reactive value that holds the currently logged in user in fava ... this should be something built at the primitive level, and fava-follows should just provide a nicer DSL on top of the primitive!!!"
    *(2026-11-03, `docs/specs/fava.md` L553–555)*

- **FR-006 (Generic `LiveQuery<V>` set composition)**: `LiveQuery<V>` MUST provide set difference (`without`), set intersection (`intersect`), set union (`union`), and keyed semijoin (`intersect_by`) over live query values without protocol-specific logic.
  - Verbatim quotes:
    > "I do want .without()"
    *(2026-11-03 22:24 UTC, `digdig` `49094/transcript^1226`)*
    > "1. yes, let's go with intersect() then"
    *(2026-11-03 22:41 UTC, `digdig` `49094/transcript^1327`)*
    > "to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those" / "implement it all"
    *(2026-11-09 15:39–15:40 UTC, `digdig` `50739/transcript^1926`, `^1939`)*

- **FR-007 (Ordered `flat_map` with `Seen` event counts and timestamps)**: `LiveQuery::sorted(By::Count | By::Newest | By::Oldest)` MUST start a live ordered list `Vec<(V, Seen)>` reporting how many selected events name each value and their newest/oldest `created_at` timestamps, alongside `set() -> Live<BTreeSet<V>>`.
  - Verbatim quotes:
    > "the thing `reposted` has, what type is that; would that type have any way of telling us stuff like \"event id x was tagged x times in the events I've seen\", or \"ids were tagged in this order\" -- this would allow someone to decide how to sort the `feed` event, such that we could sort the resulting events by \"most tagged\" or \"most recently tagged\", etc etc"
    *(2026-11-04, `docs/EXPLICIT_REQUIREMENTS.md` L3254)*
    > "3. I think we should keep the dsl like fava.subscribe(...).flat_map(event_ids) or .flat_map(authors)" / "these proposal lgtm"
    *(2026-11-04, `digdig` `49094/transcript^4066`, `^4128`)*

- **FR-008 (Meeting-point consistency on shared live input changes)**: Where two or more changing inputs meet (such as `follows(current_pubkey).without(mutes(current_pubkey))` or multiple live fields on one operation), `fava` MUST hold the previous consistent result until every participating query is current for the new input, avoiding cross-account mixes.
  - Verbatim quote:
    > "calculating the mutes' authors filter would know \"current_pubkey() changed right now\", which would trigger a recompute of the filter, but it could know that myFollows is a reactive subscription and that it's in state \"recompiling\" too ... so instead of starting the mutes subscription with authors either [bob, alice_followers] or [bob, <empty-list>] we could allow for the event cache to provide values of what it has"
    *(2026-11-03 22:41 UTC, `digdig` `49094/transcript^1327`)*

- **FR-009 (Delegated signing through logged-in session)**: `fava.sign(draft)` MUST sign via the currently logged-in session's signer and fail with `SignError::NoSigner` when logged out or read-only.
  - Verbatim quote:
    > "fava can be told \"use this signer by default\" for operations like fava.sign() or whatever"
    *(2026-10-28 08:21 UTC, `digdig` `48802/transcript^9`)*

- **FR-010 (Decrypt-once caching via optional `EncryptionStore`)**: `fava.decrypt(&event)` MUST return `Decrypted { event, plaintext }` leaving `event` untouched, treat empty content as empty plaintext without a signer, check an optional `EncryptionStore` (keyed per reader, peer, and ciphertext) before calling the signer so a hit works even in a read-only session, and record newly decrypted and encrypted (`fava.encrypt` / `draft.encrypt(&fava)`) payloads in the store.
  - Verbatim quotes:
    > "I'm inclined to think this deserves its own encryption-store with its own backing; some apps might choose to use device biometrics to open the decrypted stores"
    *(2026-11-06 08:29 UTC, `digdig` `49962/transcript^890`)*
    > "perhaps fava.encrypt() and fava.decrypt() could check if a encryption-store has been provided and decrypt() -> do you have a decrypted payload of hash x? encrypt() -> call encrypt -> get value -> store this encrypted payload, return the value"
    *(2026-11-06 08:55 UTC, `digdig` `49962/transcript^915`; confirmed `^962`: "ok, go ahead")*

- **FR-011 (Single-door `publish` agnostic of protocol drafts and encryption)**: `fava.publish(event)` MUST accept any `impl Into<Publishable>` (`EventBuilder`, protocol drafts converting into `EventBuilder`, or signed `Event`/`Arc<Event>`) and forward directly to `fava-publications` without inspecting protocol types or encrypting on the caller's behalf, surfacing `PublishError::Build(BuildError::Unencrypted)` when a draft still holds pending encrypted content.
  - Verbatim quotes:
    > "why can't fava.publish() simply call onto fava-publications crate"
    *(2026-09-10 08:21 UTC, `digdig` `1182/transcript^67`)*
    > "I don't want fava.publish to explicitly require knowing about profile or followlist or anything based on event builder; how do we do this properly?"
    *(2026-11-05 18:35 UTC, `digdig` `49962/transcript^491`)*
    > "but fava.publish wouldn't know about encryption itself, right? it would just try to finalize the event and event builder would bitch about it?"
    *(2026-11-06 09:15 UTC, `digdig` `49962/transcript^955`)*

- **FR-012 (`Subscription::close()` vs `Subscription::stop()` vs drop and `subscriptions_open()`)**: `Subscription::close()` MUST immediately release relay demand (including nested queries' relay demand) even while `requests()` is held, keeping the local cache observation alive and counted in `Fava::subscriptions_open()`; `Subscription::stop()` and dropping all handles (`Subscription` + `requests()`) MUST end both relay demand and observation and decrement `subscriptions_open()`. Both `close()` and `stop()` MUST be idempotent.
  - Verbatim quotes:
    > "I think subscriptions need a close() to be explicit, so that a demand on a subscription can close at any point, even if the thing is still refed in memory"
    > "I think we should have a close() for option a and a stop() for option b"
    *(2026-10-28 12:58–13:00 UTC, `digdig` `48804/transcript^164`, `^179`)*
    > "things I thing we should be able to peek: * total events in event store * total connections and subscriptions * total known relays"
    *(2026-11-02 07:22 UTC, `digdig` `49079/transcript^342`)*

- **FR-013 (App-triggered wake / connectivity check delegation)**: `Fava::check_connections(&self)` (and UniFFI `Fava.checkConnections()`) MUST delegate synchronously and non-blockingly to `self.inner.relays.check_connections()` without creating relays or connection demand.
  - Verbatim quote:
    > "the app could tell fava, \"bro! I think we're online but we werent a second ago, check your sockets!\""
    *(2026-12-03, `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/fava.md` A59; Option A confirmed)*

### Key Entities

- **`Fava`**: Cloneable assembly facade holding the assembled owners (`FavaObservations`, `FavaSubscriptions`, `FavaPublications`, `FavaRouting`, `FavaRelayPools`), live session state, and optional `EncryptionStore`.
- **`PreparedRouter`**: Cloneable router recipe (`Fn(&Fava, Routers) -> Routers`) allowing heterogeneous routers to be passed as one ordered list to `FavaBuilder::routers`.
- **`Filter`**: Shared, mutable live filter handle accepted by `Fava::query` and `Fava::subscribe`.
- **`LiveQuery<V>` / `SortedQuery<V>` / `ValueSubscription<V, T>`**: Lazy (`#[must_use]`) and started reactive event-to-value queries composable via `flat_map`, `without`, `intersect`, `union`, `intersect_by`, `bind_first`, and `sorted(By)`.
- **`LatestQuery<T>` / `LatestSubscription<T>`**: Lazy (`#[must_use]`) and started single-entity reads from `SubscribeBuilder::latest`, tracking the newest matched event by `(created_at, id)` with deletion fallback and no `Ord` bound on `T`.
- **`Subscription`**: Handle owning an active `Observation`, its `RelayRequests`, and its `NestedQueries`, exposing `requests()`, `backfill()`, `filters()`, `close()`, and `stop()`.
- **`PublishBuilder` / `QueryBuilder` / `SubscribeBuilder` / `SubscriptionSet`**: Operation and discovery builders (`#[must_use]`, inert until `.start()` / `.get()`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava` or absorbed into `fava`'s BDD suite:

- **Protocol knowledge in `fava`** (`fava-follows`, `fava-simple-groups`, `fava-nip51`, `fava-profile`, `fava-blossom`, `groupMessageIntent`, `shipped_materializers`, kind-specific logic): Banned 2026-07-26 (`019f9bfc`), 2026-08-29 (`1899/transcript^485`), 2026-11-05 (`49962/transcript^491`), and 2026-11-09 (`50752/transcript^222`: *"I don't want fava crate to absorb all behaviors that should exist in their specific crates"*).
- **Shutdown machinery** (`Fava::shutdown()`, non-`Clone` owner/view split, drop-to-shutdown, `EngineClosed`): Explicitly banned as YAGNI on 2026-09-24 (`docs/specs/fava.md` L291) and 2026-10-16 (`2716/transcript^6074`).
- **Account registry and session persistence** (`fava-accounts`, `fava-accounts-redb`, `Fava::accounts()`, `SessionPayload`, `Fava::new(..., signers)`): Removed 2026-09-06 (`1166/transcript^31`, `^127`), 2026-10-28 (`48802/transcript^9`), and 2026-11-02 (`48994/transcript^511`).
- **`DiagnosticsSnapshot` god-struct and store-specific metrics** (e.g. `observe_diagnostics()`, `unflushed` on `EventCache`): Rejected 2026-11-02 (`49079/transcript^342`); inspection lives directly on owners (`cache.count()`, `fava.subscriptions_open()`, `fava.pool().relays()`, `relay.nip11()`, `sub.requests()`).
- **Relay operations on `Fava`** (`fava.relay_document`, `Fava::relays()`): Rejected 2026-09-10 (`docs/specs/fava.md` L189) and replaced by `fava.pool().relay(url)` (`docs/specs/fava.md` A52).
- **Event counting (`Fava::count`), `FilterInput` / `FilterSnapshot` app exports, positional `Fava::new` / post-construction `with_encryption_store` & `with_recent_check_capacity` / separate `install_routers` step, `Scoped` handle / app-wide relay defaults, `LiveQuery::combine`, and `Subscription::eose()`**: All explicitly deleted or superseded (`docs/specs/fava.md` L200, L433, L543, A40, A49, A56; `48994/transcript^550`).
- **Behaviors owned by downstream crates**: Wire `REQ` grouping/refcounting (`fava-relay`), NIP-09 deletion and NIP-40 expiry (`fava-events`), `accepted_staleness` and `close_on_eose` wire behavior (`fava-subscriptions`), NIP-51 list editing (`fava-nip51`), and 20-attempt give-up / JSON crash durability (`fava-publications` / `fava-publications-store-json`) belong in their own crate specs and BDD suites.

---

## Flagged Gaps & Underdefined Edges *(Not in BDD)*

Verified defects and open spec gaps tracked in Plans `008` and `009` (`crates/fava` is NOT modified in this pass; these gaps are documented for follow-up implementation):

1. **`NestedQueries::sweep` leaks detached nested subscriptions when caller holds a `LiveQuery` clone** (Plan `009` FR-001, `crates/fava/src/live_query.rs:604-636`): `sweep()` stops a nested query only when `entry.node.strong_count() == 0`. If an app retains a clone of a `LiveQuery` after rebinding a `Filter` field away from it, the detached nested subscription stays open indefinitely.
2. **`Subscription::requests()` hides nested query relay requests** (Plan `009` FR-003, `crates/fava/src/lib.rs:1044-1050`): `Subscription::requests()` returns only `self.owner.demand.requests()`, hiding relay requests opened by `LiveQuery` fields even though `NestedQueries::request_view()` exists for `ValueSubscription::requests()`.
3. **Resolved (2026-12-02, `015-builder-and-lazy-api-consistency` Slice A)**: Post-construction `Fava` clone/router state splits (`with_encryption_store` / `with_recent_check_capacity`) are eliminated by moving `subscriptions`, `publications`, and immutable `encryption_store` into `Arc<Inner>` and configuring them on `FavaBuilder` before routers are constructed.
4. **Inaccurate `docs/specs/fava.md` A43 cycle claim, missing re-exports, `#[must_use]`, and doc typos** (Plan `009` FR-007):
   - `docs/specs/fava.md:954-955` (A43) claims a self-referential `Filter -> LiveQuery -> Filter` cycle *"holds"*, whereas it synchronously stack-overflows at `start()`.
   - `EventBuilder`, `PublicationId`, `PublicationState`, `PublishError`, and `StoreFailure` appear in `Fava`'s public signatures but are privately imported (`docs/specs/fava.md` A11).
   - *(Resolved 2026-12-02, `015-builder-and-lazy-api-consistency` Slice B)*: `LiveQuery`, `SortedQuery`, `SubscriptionSet`, and `LatestQuery` all carry `#[must_use]`.
   - `PreparedRouter::new` rustdoc falsely claims `fava.router::<R>()` panics (it returns `None`), and `Fava::subscriptions_open` links to nonexistent `Self::relays` instead of `Self::pool`.
5. **Missing `Fava::publications()` single-door enumeration** (Plan `008` FR-005, `crates/fava/src/lib.rs:467-473`): Callers have `publication(id)` and `stop_publication(id)` but cannot discover restored or in-flight `PublicationId`s after restart (`docs/specs/publications.md` A16).
6. **Dead `Result<(), StoreFailure>` on `Fava::stop_publication`** (Plan `008` FR-006, `crates/fava/src/lib.rs:471-473`): `FavaPublications::stop` always returns `Ok(())`, forcing callers to handle an impossible error (`docs/specs/publications.md` A17).
7. **Legacy `pads/bdd-scenarios` `fava.md` ("Continued delivery beyond the limit after relay EOSE")**: That Oct 2026 draft scenario tests backfill-limit growth owned by `fava-observations` + `fava-relay` rather than `fava` assembly; under Pablo's Nov 9 ruling (`50752/transcript^222`), it belongs in `fava-observations`, not `fava`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described `fava`-owned requirements (`FR-001` through `FR-012`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode protocol-specific behaviors, downstream crate internals, agent-invented requirements, or excluded features (`shutdown`, `fava-accounts`, `DiagnosticsSnapshot`).
- **SC-003**: `fava` retains zero dependencies on any protocol crate (`fava-follows`, `fava-simple-groups`, `fava-nip51`, `fava-profile`, `fava-blossom`, `fava-napplets`) or router implementation crate in `[dependencies]`.
- **SC-004**: `cargo test -p fava --test bdd`, `rustfmt --edition 2024 --check crates/fava/tests/bdd.rs`, and `cargo clippy --no-deps -p fava --test bdd -- -D warnings` pass cleanly, with `crates/fava/BUILD.bazel` configured for `rust_test(name = "bdd", ...)`.

## Assumptions

- Executable BDD scenarios run with in-memory `EventStore`, in-memory `PublicationStore`, `MockTransport`, and deterministic `TestAccount` signers so scenarios are fast, deterministic, and isolated from external network or disk state.
- Known bugs documented in Flagged Gaps (Plans `008` and `009`) are intentionally not asserted as broken or patched in this pass; BDD scenarios cover the verified user-described `fava` behaviors that hold today.
