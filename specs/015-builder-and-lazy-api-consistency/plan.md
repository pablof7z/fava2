# Implementation Plan: Builder & Lazy API Consistency

**Branch**: `015-builder-and-lazy-api-consistency` | **Date**: 2026-12-02 | **Spec**: [spec.md](spec.md)

**Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md), [Object & router builders contract](contracts/object-builders.md), [Lazy reads & sessions contract](contracts/lazy-reads-and-sessions.md)

## Summary

Standardize object construction, router configuration, and lazy live-read APIs across `fava2` under two idiomatic rules:

1. **Configured object construction → `Type::builder(required...).option(...).build()`** (`mut self -> Self`, no `with_` prefix, `Clone` for UniFFI):
   - `fava::Fava::builder(store, cache, pool).routers(...).encryption_store(...).recent_check_capacity(...).build()?` (deletes `Fava::new`, `with_encryption_store`, `with_recent_check_capacity`, and moves `subscriptions`, `publications`, and immutable `encryption_store` into `Arc<Inner>` — structurally eliminating the post-construction clone/router divergence without Spec 009's `Mutex` or `LruCache::resize`).
   - `fava-subscriptions::FavaSubscriptions::builder(routing, relay_for, settled).recent_check_capacity(...).build()` (deletes `new` + `with_recent_check_capacity`).
   - `fava-relay::Relay::builder(url, transport, input).req_debounce(...).build()` (deletes `new` + `with_req_debounce`).
   - `fava-router-outbox::OutboxRouter::builder(indexers).author_max_write_relays(...).build()` (deletes `OutboxRouter::build`; brings `author_max_write_relays` pre-install and into Swift/UniFFI).
   - `fava-router-fallback::FallbackRouter::build(relays)` (takes initial relays in Rust, matching `AppRouter::build(relays)` and UniFFI `fallbackRouter(relays:)`).
2. **Lazy live operations & reads → `verb(...).option(...).start()`**:
   - Add `SubscribeBuilder::latest(mapper) -> LatestQuery<T>` and `LatestSubscription<T>` in `fava` (single newest event by `(created_at, id)`, no `Ord` bound on `T`, `#[must_use]`).
   - Migrate the 3 eager reads (`fava-profile::FavaProfile::profile`, `fava-blossom::FavaBlossom::blossom_servers`, `fava-simple-groups::SimpleGroup::metadata`) to return `LatestQuery<T>`, deleting duplicate reducers in `fava-profile` and `fava-blossom` while preserving Swift `@Live` ergonomics via `.start().live()` in UniFFI shims.
   - Forward scope/relay/cache setters on `SortedQuery<V>`, add `#[must_use]` on `FavaBuilder` / `LiveQuery` / `SortedQuery` / `SubscriptionSet` / `LatestQuery`, and align `fava-blossom`'s `.with_signer(...)` → `.with_session(...)`.

Once landed, `014-nip42-support` layers `.auth_policies(...)` directly onto `FavaBuilder` and `RelayBuilder` without positional argument growth.

## Technical Context

**Language/Version**: Rust `1.99` (edition `2024`), Swift (UniFFI bindings), Bazel via `tools/bazelw` + Cargo workspace

**Primary Dependencies**: Existing workspace crates only; zero new crates or dependencies.

**Storage**: Zero persistence or schema changes.

**Testing**: `tools/bazelw test //...`, `cargo test --workspace`, Cucumber BDD suites (`fail_on_skipped()`), REPL script tests (`examples/fava-repl`), Swift tests (`fixtures/swift-fava`), and `//crates/fava-cli:swift_visibility`.

**Target Platform**: Rust library workspace + UniFFI Swift bindings (`crates/*/src/uniffi.rs`, `fixtures/swift-fava`, `examples/fava-groups`, `examples/fava-showcase`) + `examples/fava-repl`.

**Project Type**: Multi-crate Nostr client library workspace.

**Performance Goals**: Zero runtime locking for `encryption_store`, zero runtime LRU resizing, zero eager relay traffic for unstarted `LatestQuery<T>` handles.

**Constraints**:
- Strictly one door per type (delete replaced `new`/`with_*` constructors in the same change — zero shims or dual doors).
- `FavaBuilder` and `OutboxRouterBuilder` must be `Clone` and non-generic for UniFFI copy-builder projection.
- Swift `@Live` call sites (`Fava.profile(_:)`, `Fava.blossomServers(for:)`, `SimpleGroup.metadata(_:)`) stay ergonomic without exposing bare subscriptions (`docs/specs/swift-bindings.md` A18/A19).

**Scale/Scope**:
- Core builders: `fava` (~93 `Fava::new` sites + 3 Swift), `fava-subscriptions` (14 sites), `fava-relay` (32 sites), `fava-relay-pools` (1 caller update), `fava-router-outbox` (10 Rust/REPL + 2 Swift), `fava-router-fallback` (5 Rust/REPL).
- Lazy reads & sessions: `fava` (`latest_query.rs` + `SortedQuery`), `fava-profile` (~14 call sites), `fava-blossom` (~10 `blossom_servers` + 10 `with_signer` sites), `fava-simple-groups` (~9 `metadata` sites).
- Specs: `docs/specs/{fava,relays,swift-bindings}.md` and per-crate specs under `specs/crates/`.

## Constitution Check

*Pre-Design & Post-Design Gate Evaluation against `.specify/memory/constitution.md` (v1.0.0)*

| Principle | Pre-Design Check | Post-Design Re-Check |
|---|---|---|
| **I. Human Decisions Govern Behavior** | Grounded in Pablo's 2026-11-02 lazy `.start()` ruling, `FavaRelayPools::builder` pattern, and current request to unify construction and lazy reads before NIP-42. | Two subjective calls (`Fava::builder().build()?` vs `.start()?`; whether to land builders and eager-read migrations together or in 2 PRs) are flagged explicitly for sign-off. |
| **II. One Owner per Concern** | Moves single-entity newest-event reduction out of `fava-profile` and `fava-blossom` into `fava` (`SubscribeBuilder::latest`). Moves `Fava` options before `Inner` creation so `Fava` owns immutable startup config without locks. | Verified: `fava-profile` and `fava-blossom` delete their duplicated `on_change` reducers; `Fava` holds `subscriptions`, `publications`, and `encryption_store` inside `Arc<Inner>`. |
| **III. One Way to Do a Thing** | Eliminates combinatorial `Relay::new`+`with_req_debounce`, post-construction `with_*` mutators on `Fava`/`FavaSubscriptions`, Rust vs UniFFI `FallbackRouter` divergence, eager vs lazy read split, and `with_signer` vs `with_session` split. | Verified: every configured object uses `Type::builder(...).opt(...).build()`; every live read uses `.start()`; every session override uses `.with_session(...)`. |
| **IV. Build the Smallest Sound Design** | Leaves simple 0/1-arg constructors and internal cycle-breakers plain; removes Spec 009's `Mutex` + `LruCache::resize` need by solving initialization at construction time; net reduction in duplicated code across `fava-profile` and `fava-blossom`. | Verified: zero new crates, zero locks, non-generic `Clone` `FavaBuilder` via existing `impl PublicationStore for Arc<S>`. |
| **V. Prefer Clean Breaks to Technical Debt** | Deletes `Fava::new`, `Fava::with_*`, `FavaSubscriptions::new`/`with_*`, `Relay::new`/`with_req_debounce`, `OutboxRouter::build`, `with_signer` and updates all in-repo callers (Rust, REPL, Swift, specs) in the same change. | Verified: zero compatibility shims or deprecated aliases. |

**Gate Result**: PASS (with two open product calls flagged for user confirmation).

## Project Structure

### Documentation (this feature)

```text
specs/015-builder-and-lazy-api-consistency/
├── spec.md                                   # Feature specification
├── plan.md                                   # This file
├── research.md                               # Phase 0 Rust + Swift/UniFFI + codebase idioms research
├── data-model.md                             # Entities, conventions matrix, FavaBuilder startup flow
├── quickstart.md                             # End-to-end validation scenarios & commands
├── contracts/
│   ├── object-builders.md                    # Fava, FavaSubscriptions, Relay, OutboxRouter, FallbackRouter contracts
│   └── lazy-reads-and-sessions.md            # LatestQuery, SortedQuery, profile/blossom/simple-groups, with_session
└── tasks.md                                  # Phase 2 output (/speckit-tasks — not created here)
```

### Source Code (repository root)

```text
crates/
├── fava-relay/
│   └── src/{lib,relay}.rs                    # Relay::builder -> RelayBuilder (.req_debounce, .build); drop new/with_req_debounce
├── fava-relay-pools/
│   └── src/lib.rs                            # Call Relay::builder(...).req_debounce(...).build()
├── fava-subscriptions/
│   └── src/lib.rs                            # FavaSubscriptions::builder -> FavaSubscriptionsBuilder (.recent_check_capacity, .build); drop new/with_*
├── routers/
│   ├── outbox/src/{lib,uniffi}.rs            # OutboxRouter::builder -> OutboxRouterBuilder (.author_max_write_relays, .build); UniFFI projection
│   └── fallback/src/lib.rs                   # FallbackRouter::build(relays) matching AppRouter & UniFFI
├── fava/
│   └── src/
│       ├── lib.rs                            # Fava::builder -> FavaBuilder; Inner owns subscriptions/publications/encryption_store; drop Fava::new & with_*
│       ├── latest_query.rs                   # NEW: SubscribeBuilder::latest, LatestQuery<T>, LatestSubscription<T>
│       ├── live_query.rs                     # Forward scope/relay/cache setters on SortedQuery<V>; #[must_use] on query types
│       └── uniffi.rs                         # FavaBuilder UniFFI object (new, routers, recentCheckCapacity, build)
├── fava-profile/
│   └── src/{lib,uniffi}.rs                   # FavaProfile::profile -> LatestQuery<Profile>; delete read_profile; update profile_for_edit & UniFFI
├── fava-blossom/
│   └── src/{lib,server_list,auth,upload,download,list,delete,uniffi}.rs
│                                             # blossom_servers -> LatestQuery<ServerList>; delete subscribe_server_list; with_signer -> with_session
└── fava-simple-groups/
    └── src/{reads,uniffi}.rs                 # SimpleGroup::metadata -> LatestQuery<SimpleGroupMetadata>; keep metadata_query for bind_first; update UniFFI

examples/
├── fava-repl/
│   ├── modules/{fava,fava_relay,fava_router_outbox,fava_router_fallback,fava_profile,fava_blossom,fava_simple_groups}/
│   ├── src/app.rs & init.fava & commands/*.fava & showcase/**/*.fava
├── fava-showcase/ios/Sources/                # Update FavaBuilder(...) & OutboxRouterBuilder(...)
└── fava-groups/ios/Sources/                  # Update FavaBuilder(...)

fixtures/swift-fava/Tests/SwiftFavaTests/     # Update FavaBuilder(...) & OutboxRouterBuilder(...)

docs/specs/ & specs/crates/ & specs/009-*/
├── docs/specs/{fava,relays,swift-bindings}.md
├── specs/crates/{fava,fava-relay,fava-subscriptions,fava-router-outbox,fava-router-fallback,fava-profile,fava-blossom,fava-simple-groups}/spec.md
└── specs/009-fava-reactivity-and-facade-hygiene/ (note US4/FR-004 superseded by 015)
```

**Structure Decision**: Group into two clean sequential slices (landable as one cohesive PR or two stacked PRs depending on user preference):
- **Slice A — Object & Router Builders**: `fava-relay`, `fava-relay-pools`, `fava-subscriptions`, `fava-router-outbox`, `fava-router-fallback`, `fava` (`FavaBuilder` + `Inner` consolidation), plus all call sites (Rust, REPL, Swift, BDD).
- **Slice B — Lazy Reads & Session Alignment**: `fava` (`LatestQuery<T>` + `SortedQuery` chaining + `#[must_use]`), `fava-profile`, `fava-blossom` (`blossom_servers` + `.with_session`), `fava-simple-groups` (`metadata`), plus REPL/UniFFI/BDD updates.

## Coordination with Other Specs

- **`014-nip42-support`**: Depends cleanly on Slice A — once `FavaBuilder` and `RelayBuilder` exist, `014-nip42-support` adds `.auth_policies(...)` to both with zero `Fava::new` arity churn. Update `specs/014-nip42-support/{plan,data-model,contracts/*}.md` to target `FavaBuilder::auth_policies(...)` and `RelayBuilder::auth_policies(...)` after user sign-off.
- **`009-fava-reactivity-and-facade-hygiene` (Draft)**: Slice A supersedes Spec 009's US4/FR-004 (`Mutex` on `encryption_store` + `LruCache::resize`) by solving both at construction time, and Slice B completes Spec 009's FR-007 (`#[must_use]` on lazy queries).

## Complexity Tracking

No Constitution violations require justification. Net code complexity decreases by removing duplicated reducers (`read_profile`, `subscribe_server_list`), eliminating `Mutex`/resize workarounds, and unifying Rust/UniFFI factories.

## Settled Product Decisions (2026-12-02)

1. **Terminal verb on `Fava::builder(...)`**: **`.build()?`** (confirmed by user: `"1. yes, build()"`). Every `*::builder()` terminates in `.build()`.
2. **Slicing**: **Land Slice A (object & router builders) first**, completely standalone and unrelated to NIP-42 (`"2. yes, land this build stuff first completly unrelated to nip-42 or anything else"`). Slice B (lazy single-entity reads via `LatestQuery<T>` + `fava-blossom` `.with_session`) stays a separate follow-up.
