# Implementation Plan: Composable Relay Building

**Branch**: `017-relay-building` | **Date**: 2026-12-03 (updated 2026-12-05) | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/017-relay-building/spec.md`

## Summary

Make `fava2` capable of building personal and custom programmable Nostr relays (Khatru-style) in Rust by unifying clients and relays on **one** shared stack of primitives—no parallel relay storage trait and no second SQLite implementation. The plan upgrades shared primitives across `fava-primitives`, `fava-event-model`, `fava-event-store` (`fava-event-store-sqlite`, `fava-event-store-memory`), `fava-events`, `fava-observations`, and `fava-relay` (bidirectional NIP-01 wire framing and `FilterSnapshot` deserialization ignoring unknown non-`#` keys, single-owner `FilterIndex` with `specs/009`'s empty-filter fix, single-owner Nostr event rules with `specs/010`'s deletion normalization, explicit verification trust, hard-deleting replaced rows while deleting `EventCache::versions` and `stop`'s `restored` parameter in favor of a ~25-line private `displaced` map in `fava-events`, backend-side `expires_at` filtering before `LIMIT`, `EventStore::flush()`, `MemoryStoreBackend::unbounded()`, and `Result` on storage reads and one-shot queries while keeping live subscriptions infallible), adds a thin Rust-only `fava-relay-server` crate directly over `Arc<dyn EventCache>` (single-port `hyper` HTTP/1.1 NIP-11 + WebSocket upgrade via `tokio-tungstenite`, NIP-01 sessions with slow-peer isolation and zero post-`EOSE` ID retention, server NIP-42 `AUTH`, and write/read policy hooks), and dogfoods it via a tiny ~100-line `fixtures/local-relay` binary to delete the external patched `nostr-rs-relay` and `@protobuf` Bazel dependency graph.

## Technical Context

**Language/Version**: Rust `1.99` (`rust-toolchain.toml` `1.99.1`), edition `2024`
**Primary Dependencies**: `tokio 1.54.1` (`net`, `io-util`, `sync`, `time`, `rt-multi-thread`, `macros`), `tokio-util 0.7.20`, `tokio-tungstenite 0.30.0`, `hyper 1.12.0` (`server`, `http1`), `hyper-util 0.1.21` (`tokio`), `http 1.5.0`, `http-body-util 0.1.5` (all already in `Cargo.lock`; `hyper/server` pulls only `httpdate 1.0.3`), `futures-util 0.3.34`, `bytes 1.12.1`, `getrandom 0.4.3`, `serde 1.0.229`, `serde_json 1.0.154` (with `raw_value`), `async-trait 0.1.89`; plus `clap 4.6.7` in `fixtures/local-relay` only
**Storage**: Unified `fava-event-store` (`EventCache` + `fava-event-store-sqlite` / `fava-event-store-memory` / custom `StoreBackend`) shared by clients and relays. Fire-and-forget async writes + `EventStore::flush()` on shutdown; replaced rows hard-deleted; expired events filtered inside backends before `LIMIT`; `MemoryStoreBackend::unbounded()` via `LruCache::unbounded()`; `Result<_, CacheError>` on storage reads
**Testing**: `cargo test` + `tools/bazelw test`, Cucumber BDD (`cucumber 0.23.0`) in `crates/fava-relay-server/tests/bdd.rs`, UniFFI build check (`tools/bazelw build --//:uniffi //crates/...`), plus Bazel E2E suites (`//fixtures/e2e-support:ordinary-checks`, `//examples/fava-repl:...`)
**Target Platform**: Rust library only on existing workspace targets (`aarch64-apple-darwin` in Bazel, standard Cargo targets). Swift/UniFFI bindings and Linux Bazel server triples are out of scope for v1
**Project Type**: Multi-crate Rust workspace library (`crates/fava-relay-server`) + minimal workspace test/REPL fixture binary (`fixtures/local-relay`)
**Performance Goals**: Zero ingestion stalls under slow/unresponsive peers; bounded O(active subscriptions) memory across 10,000+ regular and ephemeral post-`EOSE` deliveries; inverted anchor-indexed live fan-out reusing `fava-observations`'s selectivity design
**Constraints**: Minimal dependency delta (reusing `hyper`/`hyper-util`/`http`/`http-body-util`/`tokio-tungstenite` already in `Cargo.lock`, adding only `httpdate` with zero duplicated `tokio-tungstenite`/`base64`/`sha1` versions and zero `MODULE.bazel` edits needed beyond removing `nostr-rs-relay`/`@protobuf`); zero client-only dependencies (`fava-publications`, `fava-routing`, `fava-relay-pools`, `fava-signer`) in `fava-relay-server`; zero Swift/UniFFI breakage; net machinery reduction in `fava-event-store` (`EventCache::versions` & `restored` deleted); coordinate cleanly with `specs/009` and `specs/010`
**Scale/Scope**: Personal / custom programmable relays (Khatru-style) and in-repo E2E/REPL dogfooding; aligned shared primitive updates across `fava-primitives`, `fava-event-model`, `fava-event-store` (+ `sqlite`/`memory`), `fava-events`, `fava-observations`, `fava-relay` (+ ~5 one-shot query call sites in `fava`/`fava-blossom`/`examples/fava-repl`), 1 new library crate (`fava-relay-server`), 1 tiny fixture binary (`fixtures/local-relay`), deletion of `fixtures/nostr-rs-relay` + `@protobuf`, and spec/ledger reconciliation in `docs/`

## Constitution Check

*GATE: Evaluated before Phase 0 research and re-checked after Phase 1 design.*

| Principle | Pre-Design Check | Post-Phase 1 Design Check |
| --- | --- | --- |
| **I. Human Decisions Govern Behavior** | PASS — Matches all owner rulings on 2026-12-03 and 2026-12-05: Option B (`fava-relay-server`), unified `fava-event-store` with fire-and-forget + `flush()`, hard-deleting replaced versions + lightweight in-memory V1 rollback, `Result` on storage reads & one-shot queries while keeping live subscriptions infallible, NIP-01/11/42 + policies, Rust-only, ignoring unknown non-`#` filter keys, real HTTP server dependency (`hyper`), coordinated with `specs/009`/`010`. | PASS — Every contract directly reflects these rulings; `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/` updates (resolving A12 in `product.md`/`boundaries.md`, A14 in `fava.md`, and reconciling `event-store.md`/`events.md`) are explicit deliverables. |
| **II. One Owner per Concern** | PASS — Server transport/sessions/NIP-11/NIP-42/policies live in `fava-relay-server`; storage lives once in `fava-event-store`; outbound client connections stay in `fava-relay`. | PASS — One wire codec & `FilterIndex` (`fava-primitives`), one event-rule module (`fava-event-model::rules`), one storage layer (`fava-event-store`), one rollback map private to `fava-events::Worker`, zero client deps in `fava-relay-server`. |
| **III. One Way to Do a Thing** | PASS — Clients and relays must share the same storage, rules, wire codec, and filter index. | PASS — Eliminated `RelayStore`, `MemoryRelayStore`, and any second SQLite implementation: the exact same `EventStore<SqliteStoreBackend>` / `EventStore<MemoryStoreBackend>` works for both `Fava` and `RelayServer`. |
| **IV. Build the Smallest Sound Design** | PASS — Deletes machinery wherever possible even at minor edge-case trade-offs; excludes multi-tenant daemon features, NIP-45 `COUNT`, NIP-50 search, Swift/UniFFI, and Linux Bazel triples. | PASS — Deletes `EventCache::versions`, deletes `restored` from `stop()`, drops speculative `accept_with_outcome`, avoids cursor pagination & secondary-index `id` bloat, avoids hand-rolled HTTP parsing by reusing already-locked `hyper`/`hyper-util`/`http`/`http-body-util` + `tokio-tungstenite` (adding only `httpdate`), ignores unknown filter keys instead of over-validating, and keeps `fixtures/local-relay` to ~100 lines. |
| **V. Prefer Clean Breaks to Technical Debt** | PASS — Clean breaks on internal interfaces; no compatibility shims. | PASS — Clean breaks on `RelayMessage::Ok.message: String`, `FavaEvents::accept` vs. `accept_local`, `EventCache` `Result` reads & removed `versions`/`restored`, and clean deletion of `fixtures/nostr-rs-relay/`, `nostr-rs-relay-post-bind.patch`, and `@protobuf`. |

**Gate Result**: **PASS** (zero unjustified violations pre-design and post-design).

## Project Structure

### Documentation (this feature)

```text
specs/017-relay-building/
├── plan.md                      # This file ($speckit-plan output)
├── research.md                  # Phase 0 architectural decisions & trade-offs
├── data-model.md                # Phase 1 entities, validation rules & state transitions
├── quickstart.md                # Phase 1 runnable validation scenarios
├── contracts/
│   ├── primitives.md            # Shared fava-primitives / fava-event-model / fava-event-store / fava-events / fava-observations / fava-relay contracts
│   ├── relay-server.md          # fava-relay-server public Rust API & wire/HTTP contract
│   └── local-relay-cli.md       # fixtures/local-relay CLI & Bazel replacement contract
├── checklists/
│   └── requirements.md          # Spec quality checklist (16/16 passed)
└── tasks.md                     # Phase 2 output ($speckit-tasks)
```

### Source Code (repository root)

```text
Cargo.toml                                     # Add crates/fava-relay-server, fixtures/local-relay; promote hyper, hyper-util, http, http-body-util
MODULE.bazel                                   # Remove protobuf, nostr_rs_relay_crates, and nostr-rs-relay annotation
BUILD.bazel                                    # Replace //:nostr-rs-relay alias with //:local-relay

crates/
├── fava-primitives/
│   ├── Cargo.toml                             # Enable serde_json raw_value feature
│   └── src/
│       ├── filter.rs                          # Add custom Deserialize for FilterSnapshot
│       ├── filter_index.rs                    # NEW: single-owner Anchor + FilterIndex<K> (with specs/009 matches_nothing fix)
│       ├── wire.rs                            # NEW: bidirectional ClientMessage/RelayMessage/WireError moved from fava-relay
│       └── lib.rs                             # Export wire and filter_index
├── fava-event-model/
│   └── src/
│       ├── rules.rs                           # NEW: VerifyTrust, AdmissionOutcome, verify_event, deletion_targets (specs/010 normalized), supersedes, check_lifecycle_gate
│       └── lib.rs                             # Export rules
├── fava-event-store/
│   └── src/
│       └── lib.rs                             # CacheError, Result on reads, flush(), resolve_deletions(), hard-delete replaces (incl. Write::record_ids), delete versions() & stop() restored param
├── event-store/
│   ├── sqlite/src/
│   │   ├── lib.rs                             # Nullable expires_at BLOB column (values::timestamp), hard-delete replaces, drop stop() restored param
│   │   └── records.rs                         # Filter expires_at >= now before LIMIT
│   └── memory/src/
│       └── lib.rs                             # MemoryStoreBackend::unbounded(), hard-delete replaces, filter expired before truncate, drop stop() restored param
├── fava-events/
│   └── src/
│       ├── verify.rs                          # Explicit VerifyTrust (remove empty-relays bypass)
│       └── lib.rs                             # Delegate rules to fava-event-model::rules & resolve_deletions; local_event_callback/accept_local; private displaced V1 map; Result on query; honest Err handling
├── fava-observations/
│   └── src/
│       ├── routing.rs                         # Delegate per-scope inverted index to fava_primitives::FilterIndex (matching_slots)
│       └── lib.rs                             # Result on query(); graceful empty-backfill on observe() refilter error
├── fava-relay/
│   └── src/
│       └── wire.rs                            # Re-export fava_primitives::wire (preserving event_id & unboxed Event; Ok.message: String)
├── fava/ & crates/fava-publications/ & crates/fava-blossom/
│   └── ...                                    # Wire local_event_callback; re-export CacheError from fava; propagate Result on QueryBuilder::get
└── fava-relay-server/                         # NEW Rust-only crate (no uniffi, no rusqlite, no client deps)
    ├── Cargo.toml
    ├── BUILD.bazel
    ├── README.md
    ├── src/
    │   ├── lib.rs                             # Public exports, RelayServer, RelayServerBuilder, RelayHandle (over Arc<dyn EventCache>)
    │   ├── policy.rs                          # RelayPolicy trait, ConnectionContext, WriteDecision, ReadDecision
    │   ├── info.rs                            # NIP-11 RelayInfo
    │   ├── auth.rs                            # NIP-42 AuthConfig, challenge generation, kind 22242 verification
    │   ├── http.rs                            # Single-port hyper HTTP/1.1 server, NIP-11/CORS responder, and hyper upgrade -> tokio-tungstenite WebSocketStream
    │   ├── hub.rs                             # SubscriptionHub over FilterIndex, gap-free Backfilling->Live handoff, non-blocking fan-out
    │   └── session.rs                         # Per-connection WS reader/writer tasks, bounded outbound queue, EVENT/REQ/CLOSE/AUTH handling
    └── tests/
        ├── bdd.rs                             # Cucumber BDD runner
        └── features/                          # Gherkin feature files (NIP-01, policies, NIP-11, NIP-42, slow-peer/bounded-memory)

fixtures/
├── local-relay/                               # NEW ~100-line CLI binary over fava-relay-server + fava-event-store-sqlite/memory
│   ├── Cargo.toml
│   ├── BUILD.bazel
│   └── src/
│       └── main.rs                            # CLI flags, FAVA_E2E_READY_FIFO readiness, SIGTERM shutdown + flush
├── e2e-support/
│   ├── BUILD.bazel                            # Point ordinary-checks to //:local-relay
│   └── live/
│       ├── BUILD.bazel                        # Point fixture_files to //:local-relay
│       └── run-local-relay.sh                 # Invoke fava-local-relay directly (drop nostr-rs-relay config.toml)
└── nostr-rs-relay/                            # DELETED (along with root nostr-rs-relay-post-bind.patch)

examples/fava-repl/                            # Update BUILD.bazel to //:local-relay & 2 one-shot query Result sites
specs/crates/fava-relay-server/spec.md         # Crate BDD specification matching workspace convention
docs/
├── EXPLICIT_REQUIREMENTS.md                   # Record 2026-12-03 & 2026-12-05 relay-building, hard-delete, read-Result, filter-decoding, and HTTP-dep rulings
└── specs/
    ├── README.md                              # Link relay-server.md
    ├── product.md                             # Resolve assumption A12; add fava-relay-server to owners/crates
    ├── boundaries.md                          # Resolve assumption A12; update owner map & direction of knowledge
    ├── fava.md                                # Resolve assumption A14 (fava stays client-only facade)
    ├── relay-server.md                        # NEW specification for fava-relay-server
    ├── event-store.md                         # Document hard-delete replaces, expires_at, flush(), Result reads, removed versions()/restored
    ├── events.md                              # Document explicit VerifyTrust, shared rules, private displaced V1 map, Result query
    ├── observations.md                        # Document FilterIndex delegation, Result query, infallible observe()
    ├── primitives.md                          # Document FilterSnapshot Deserialize, wire, FilterIndex
    ├── relays.md                              # Document wire delegation to fava-primitives::wire
    ├── swift-bindings.md                      # Update local relay instructions (nostr-rs-relay retired)
    └── verification.md                        # Update local relay fixture notes (nostr-rs-relay retired)
```

**Structure Decision**: Unify clients and relays on `fava-event-store` (`fava-event-store-sqlite` / `fava-event-store-memory`), add a single thin `crates/fava-relay-server/` library crate (zero client or SQLite dependencies), and put the ~100-line dogfooding CLI binary in `fixtures/local-relay/` (replacing `fixtures/nostr-rs-relay/`). Core shared primitives (`wire`, `FilterIndex`, `FilterSnapshot::Deserialize`, `rules`, `AdmissionOutcome`) live in `fava-primitives` and `fava-event-model` so every Nostr rule and storage adapter has exactly one implementation across the entire workspace.

## Complexity Tracking

No constitution violations to justify. Unifying on `fava-event-store` actively **removes** complexity (`EventCache::versions`, `stop()`'s `restored` parameter, replaced-version query filtering, no second storage trait, no second SQLite store, and deletion of `fixtures/nostr-rs-relay/`, `nostr-rs-relay-post-bind.patch`, and `@protobuf`).
