# Implementation Plan: NIP-29 Relay Support (`fava-relay-nip29`)

**Branch**: `024-fava-relay-nip29` | **Date**: 2026-12-13 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/024-fava-relay-nip29/spec.md`

## Summary

Add a minimal, protocol-agnostic post-admission hook (`WriteEffects`, fallible `RelayPolicy::on_stored`, `RelayPolicy::supported_nips`) and serialized `on_write` + deferred-commit `prepare_stored_event` gate under `ServerState::admission` inside `fava-relay-server`, then build a new Rust-only `fava-relay-nip29` crate implementing Khatru/`relay29`-style NIP-29 relay-based groups over `fava-relay-server`, `fava-event-store`, `fava-event-builder`, and `fava-signer`—with zero client dependencies in `[dependencies]`, zero `Cargo.lock` changes, full `private`/`restricted`/`hidden`/`closed` (without existence oracles) + `supported_kinds` + `previous`-tag enforcement, monotonic relay-signed `39000`–`39003`/`39005` state emission, startup state reconstruction from persisted events, and full interoperability with `fava-simple-groups` and `tts29`.

## Technical Context

**Language/Version**: Rust `1.99` (`rust-toolchain.toml` `1.99.1`), edition `2024`
**Primary Dependencies**:
- `fava-relay-server`: existing dependencies (`fava-primitives`, `fava-event-model`, `fava-event-store`, `tokio`, `tokio-tungstenite`, `hyper`, `hyper-util`, `http`, `http-body-util`, `futures-util`, `bytes`, `getrandom`, `serde`, `serde_json`, `async-trait`, `tokio-util`) — zero new dependencies added.
- `fava-relay-nip29` `[dependencies]`: `fava-relay-server`, `fava-primitives`, `fava-event-model`, `fava-event-store`, `fava-event-builder`, `fava-signer`, `async-trait`, `tokio` (manual `Display`/`Error`/`From<CacheError>` for `Nip29Error`; no `thiserror`, zero `Cargo.lock` changes).
- `fava-relay-nip29` `[dev-dependencies]`: `fava-signer-local`, `fava-event-store-memory`, `fava-event-store-sqlite`, `fava-simple-groups`, `fava`, `fava-publications-store-memory`, `fava-relay`, `fava-relay-pools`, `fava-transport-websocket`, `fava-test-support`, `cucumber`, `futures-util`, `tokio-tungstenite`, `serde_json`, `reqwest`, `tempfile`.
**Storage**: Reuses `fava-event-store` (`Arc<dyn EventCache>`) directly with zero new database schemas or storage traits; persists relay-signed `39000`–`39005` state events and `9009` invite events in `store` and reconstructs in-memory state on startup.
**Testing**: `cargo test` + `tools/bazelw test`, unit tests and Cucumber BDD (`cucumber 0.23.0`) in both `crates/fava-relay-server` and `crates/fava-relay-nip29`, plus real loopback `fava` + `fava-simple-groups` + `WebSocketTransport` integration tests covering `tts29` bootstrap/publish flows.
**Target Platform**: Rust library only on existing workspace targets (`aarch64-apple-darwin` in Bazel, standard Cargo targets). Swift/UniFFI bindings and standalone NIP-29 relay binaries are out of scope.
**Project Type**: Workspace extension (`crates/fava-relay-server` hook) + new Rust library crate (`crates/fava-relay-nip29`).
**Performance Goals**: O(1) synchronous `can_read_event` visibility checks under `std::sync::RwLock` (never held across `.await`); serialized `admission.lock()` held only for stored events; zero per-event storage scans during reads beyond existing `EventCache::query`.
**Constraints**: Zero NIP-29 awareness or signer/client dependencies in `fava-relay-server`; zero client crates (`fava`, `fava-simple-groups`, `fava-publications`, `fava-routing`, `fava-relay`, `fava-relay-pools`, `fava-signer-local`, `fava-event-store-memory`) in `fava-relay-nip29` `[dependencies]`; zero `Cargo.lock` changes; zero lock-across-await or deadlock risk with `SubscriptionHub::broadcast`; all `EventCache` calls in `async fn on_write`/`on_stored` wrapped in `tokio::task::spawn_blocking`; strictly monotonic `created_at` (`max(now, group.last_emitted_at + 1)` and above `max(retired_watermark, store.latest.created_at, store.latest.deleted_before).saturating_add(1)` on recreated groups).
**Scale/Scope**: 1 updated server crate (`crates/fava-relay-server`), 1 new library crate (`crates/fava-relay-nip29`), root workspace `Cargo.toml`, crate BDD specs (`specs/crates/fava-relay-nip29/spec.md`, `specs/crates/fava-relay-server/spec.md`), and product docs (`docs/specs/README.md`, `docs/specs/boundaries.md`, `docs/specs/relay-server.md`, `docs/specs/relay-nip29.md`, `docs/EXPLICIT_REQUIREMENTS.md`).

## Constitution Check

*GATE: Evaluated before Phase 0 research and re-checked after Phase 1 design.*

| Principle | Pre-Design Check | Post-Phase 1 Design Check |
| --- | --- | --- |
| **I. Human Decisions Govern Behavior** | PASS — Implements the requested two-crate split (`fava-relay-server` protocol-agnostic hook + `fava-relay-nip29` crate) with Khatru/`relay29` ergonomics, `fava-simple-groups` metadata shape, and `tts29` bootstrap/publish compatibility. | PASS — Every requirement (`FR-001`..`FR-010`) and contract matches the architectural direction with zero speculative flags or extra binaries. |
| **II. One Owner per Concern** | PASS — `fava-relay-server` owns HTTP/WebSocket transport, NIP-01/11/42 mechanics, `EventCache` admission, and `SubscriptionHub`; `fava-relay-nip29` owns all NIP-29 relay state, rules, signing of `39000`–`39005`, and authorization. | PASS — `fava-relay-server` knows zero NIP-29 kinds or tags (`WriteEffects`, `on_stored`, and `supported_nips` are generic); `fava-relay-nip29` delegates wire/storage/HTTP/AUTH/signing to `fava-relay-server`, `fava-event-store`, `fava-event-builder`, and `fava-signer` and depends on zero client crates. |
| **III. One Way to Do a Thing** | PASS — Reuses `fava-event-store`, `fava-event-model::rules`, `fava-event-builder`, `fava-signer`, and `fava-relay-server`'s `RelayPolicy` instead of duplicating storage or serving loops. | PASS — One `Nip29Relay` builder, one `ActionAuthorizer` trait (with blanket closure impl and `.allow_action` predicate helper), one monotonic state-event minting path via `WriteEffects::emit`, and one canonical `relay_server(&self) -> RelayServerBuilder` entry point preventing split-store misconfiguration. |
| **IV. Build the Smallest Sound Design** | PASS — Minimal `WriteEffects` struct + `on_stored` + `supported_nips` hook on `RelayPolicy`; no custom query engine or NIP-29 client dependencies. | PASS — Persists `39000`–`39005` via `WriteEffects::emit` so startup only reads state events + `9009` invites (with `.limit(usize::MAX)`), avoiding log replay; reuses `fava_relay_server::WriteDecision` in `ActionAuthorizer` instead of inventing a duplicate enum; avoids arbitrary `previous` ring caps while supporting `Ignore`/`VerifyKnown`/`Require`. |
| **V. Prefer Clean Breaks to Technical Debt** | PASS — Clean addition to `RelayPolicy` (with defaults so existing policies compile unchanged) and clean `RelayInfo::finalize` signature update inside `fava-relay-server` (`pub(crate)`). | PASS — Zero compatibility shims or dead code; `docs/specs/` and `specs/crates/` updated alongside implementation. |

**Gate Result**: **PASS** (zero unjustified violations pre-design and post-design).

## Project Structure

### Documentation (this feature)

```text
specs/024-fava-relay-nip29/
├── spec.md                              # Feature specification (user stories, edge cases, FRs, SCs)
├── research.md                          # Phase 0 research, Khatru/relay29 comparison & design rationale
├── plan.md                              # This file ($speckit-plan output)
├── data-model.md                        # Entities, state transitions, flag matrix, lock ordering
├── quickstart.md                        # Phase 1 runnable validation & interop scenarios
├── contracts/
│   ├── relay-server-hook.md             # Exact fava-relay-server public hook & admission contract
│   └── fava-relay-nip29.md              # Exact fava-relay-nip29 public API, kinds, tags & error prefixes
└── tasks.md                             # Phase 2 output (dependency-ordered implementation & test tasks)
```

### Source Code (repository root)

```text
Cargo.toml                               # Add crates/fava-relay-nip29 member; add fava-relay-nip29 to [workspace.dependencies] (zero Cargo.lock changes)

crates/
├── fava-relay-server/
│   ├── README.md                        # Document WriteEffects / fallible on_stored / supported_nips hook
│   ├── src/
│   │   ├── lib.rs                       # Re-export WriteEffects; pass policy.supported_nips() into RelayInfo::finalize
│   │   ├── info.rs                      # Update pub(crate) RelayInfo::finalize(auth_enabled, extra_nips)
│   │   ├── policy.rs                    # Add WriteEffects, fallible RelayPolicy::on_stored, RelayPolicy::supported_nips
│   │   └── session.rs                   # Serialize stored on_write + prepare_stored_event + fallible on_stored + deferred commit under admission.lock()
│   └── tests/
│       ├── bdd.rs                       # Step definitions for serialized on_write + on_stored WriteEffects scenarios
│       └── features/policies.feature    # BDD scenarios for serialized on_write, fallible on_stored emit/delete/mark_deleted, & supported_nips
│
└── fava-relay-nip29/                    # NEW Rust-only crate (zero client deps, zero rusqlite, zero uniffi, zero thiserror)
    ├── Cargo.toml                       # Normal deps: server/primitives/model/store/builder/signer/async-trait/tokio; dev-deps include reqwest, fava-event-store-sqlite, tempfile
    ├── BUILD.bazel                      # Bazel lib, doc, unit tests, and bdd target
    ├── README.md                        # Concise crate usage & Quickstart doc tests
    ├── src/
    │   ├── lib.rs                       # Public API, kind constants, Nip29Relay, Nip29RelayBuilder, Nip29Error, startup load
    │   ├── types.rs                     # RoleDefinition, GroupMetadata, PinTarget, GroupSnapshot, PreviousTagPolicy
    │   ├── actions.rs                   # Nip29Action, PutUserTarget, ActionContext, ActionAuthorizer, DefaultAuthorizer, parsing
    │   ├── state.rs                     # Internal GroupState, invite tracking, monotonic timestamps, 39000..=39005 builder/decoder
    │   └── policy.rs                    # RelayPolicy impl (on_write, on_stored, on_req, can_read_event, supported_nips)
    └── tests/
        ├── bdd.rs                       # Cucumber runner for NIP-29 server + fava-simple-groups + tts29 interop scenarios
        └── features/
            ├── lifecycle.feature        # 9007/9008/9000/9001/9002/9005/9009/9010/9021/9022, monotonic timestamps, 39000..=39005 rejection, restart
            ├── access_flags.feature     # Distinct private/restricted/hidden/closed flags, supported_kinds, previous tag policies
            ├── authorization.feature    # Custom default_roles, creator_roles, authorizer, allow_action, concurrency serialization
            └── client_interop.feature   # Real WebSocket fava + fava-simple-groups + tts29 bootstrap/publish end-to-end scenarios

specs/crates/
├── fava-relay-server/spec.md            # Update crate spec for WriteEffects / on_stored / serialized on_write
└── fava-relay-nip29/spec.md             # NEW crate BDD specification matching repo convention

docs/
├── EXPLICIT_REQUIREMENTS.md             # Record any user rulings if applicable
└── specs/
    ├── README.md                        # Index relay-nip29.md
    ├── boundaries.md                    # Record fava-relay-nip29 owner & dependency boundary
    ├── relay-server.md                  # Update A3/A6/A8/Design for serialized on_write, WriteEffects, supported_nips
    └── relay-nip29.md                   # NEW product spec for fava-relay-nip29
```

**Structure Decision**: Keep `fava-relay-server` protocol-agnostic with one minimal `WriteEffects` + `on_stored` + `supported_nips` extension and serialized stored `on_write` under `admission.lock()`. Implement all NIP-29 relay semantics, group state, and signing in a dedicated `crates/fava-relay-nip29/` crate reusing `fava2`'s existing server, storage, event-builder, and signer primitives directly, with client crates (`fava-simple-groups`, `fava`) appearing strictly in `[dev-dependencies]` for integration verification.

## Complexity Tracking

No constitution violations to justify. Reusing `EventCache` for persisted `39000`–`39005` + `9009` storage avoids building a custom query engine or transaction replay log, and reusing `fava_relay_server::WriteDecision` inside `ActionAuthorizer` avoids introducing a duplicate authorization enum.
