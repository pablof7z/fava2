---

description: "Executable task list for Composable Relay Building (017-relay-building)"
---

# Tasks: Composable Relay Building

**Input**: Design documents from `/specs/017-relay-building/`

**Prerequisites**: [plan.md](plan.md), [spec.md](spec.md), [research.md](research.md), [data-model.md](data-model.md), [contracts/](contracts/), [quickstart.md](quickstart.md)

**Tests**: Included per `spec.md` (`SC-002`, `SC-003`, `SC-004`, `SC-005`) and `plan.md` (unit tests for core primitives, updated client store/events BDD suites, new Cucumber BDD suite in `crates/fava-relay-server/tests/bdd.rs`, slow-peer/bounded-memory stress tests, UniFFI build verification, and Bazel E2E dogfooding).

**Organization**: Tasks are grouped by user story (`US1`–`US5`) so each story is an independently testable increment built on a unified `fava-event-store` and shared primitives foundation.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`–`[US5]`), used only in user story phases
- Exact file paths are included in every task description

## Path Conventions

- Workspace root: `Cargo.toml`, `MODULE.bazel`, `BUILD.bazel`
- Shared core crates: `crates/fava-primitives/`, `crates/fava-event-model/`, `crates/fava-event-store/`, `crates/event-store/{sqlite,memory}/`, `crates/fava-events/`, `crates/fava-observations/`, `crates/fava-relay/`, `crates/fava/`
- New Rust-only serving crate: `crates/fava-relay-server/` (no `uniffi`, no `rusqlite`, no client-only deps)
- New dogfooding binary: `fixtures/local-relay/` (replaces `fixtures/nostr-rs-relay/`)

---

## Phase 1: Setup (Workspace & Crate Scaffolding)

**Purpose**: Wire workspace membership, promote `hyper`/`hyper-util`/`http`/`http-body-util` (already in `Cargo.lock`), scaffold the new crate and local relay binary, and record the owner's 2026-12-03 and 2026-12-05 rulings in product authority docs before/alongside implementation (`FR-019`).

- [x] T001 Update `Cargo.toml` to add `crates/fava-relay-server` and `fixtures/local-relay` to `[workspace.members]`, promote `hyper = { version = "1.12.0", features = ["server", "http1"] }`, `hyper-util = { version = "0.1.21", features = ["tokio"] }`, `http = "1.5.0"`, `http-body-util = "0.1.5"`, and `fava-relay-server = { path = "crates/fava-relay-server" }` to `[workspace.dependencies]`, and enable `serde_json` `raw_value` feature in `crates/fava-primitives/Cargo.toml`
- [x] T002 [P] Scaffold Rust-only `crates/fava-relay-server/` with `crates/fava-relay-server/Cargo.toml` (no `uniffi`, no `rusqlite`, no client-only deps; `[[test]] name = "bdd" harness = false`), `crates/fava-relay-server/BUILD.bazel` (`lib`, `doc`, `tests`, `bdd` targets), `crates/fava-relay-server/README.md`, and empty module layout in `crates/fava-relay-server/src/lib.rs` (depends on T001)
- [x] T003 [P] Scaffold `fixtures/local-relay/` with `fixtures/local-relay/Cargo.toml`, `fixtures/local-relay/BUILD.bazel` (`rust_binary` target `fava-local-relay`), and placeholder `fixtures/local-relay/src/main.rs` (depends on T001)
- [x] T004 [P] Record the owner's 2026-12-03 and 2026-12-05 relay-building, hard-delete, read-`Result`, filter-undervalidation, and HTTP-dependency rulings in `docs/EXPLICIT_REQUIREMENTS.md`, resolve assumption A12 in `docs/specs/product.md` and `docs/specs/boundaries.md`, and resolve assumption A14 in `docs/specs/fava.md`

---

## Phase 2: Foundational (Shared Primitives, Rules, and Unified `fava-event-store`)

**Purpose**: Establish the single-owner wire codec, inverted filter index, Nostr event rules, explicit verification trust, and unified `fava-event-store` (`Result` reads, `flush()`, shared `resolve_deletions`, hard-deleted replacements, `expires_at` BLOB backend filtering, `MemoryStoreBackend::unbounded()`, private `Worker.displaced` V1 rollback, and updated client BDD features).

**⚠️ CRITICAL**: No user story work can begin until this phase is complete.

- [x] T005 [P] Implement custom `Deserialize` for `FilterSnapshot` in `crates/fava-primitives/src/filter.rs` enforcing `data-model.md` §1.1 (`FilterSnapshot.ids`, `FilterSnapshot.authors`, `FilterSnapshot.kinds`, `FilterSnapshot.since`, `FilterSnapshot.until`, `FilterSnapshot.limit`, `FilterSnapshot.generic_tags`) with unit tests covering valid filters, empty arrays, `limit: 0`, malformed `#` tags, duplicate keys, `null` values, and ignoring unknown non-`#` keys (`"search"`, custom fields) matching `Event::Deserialize`
- [x] T006 [P] Move and extend bidirectional NIP-01 wire framing in `crates/fava-primitives/src/wire.rs` (export from `crates/fava-primitives/src/lib.rs`) per `contracts/primitives.md` §1.2 and `data-model.md` §1.2 (`ClientMessage.Event`, `ClientMessage.Req.subscription_id`, `ClientMessage.Req.filters`, `ClientMessage.Close.subscription_id`, `ClientMessage.Auth`, `RelayMessage.Event.subscription_id`, `RelayMessage.Event.event`, `RelayMessage.Eose.subscription_id`, `RelayMessage.Closed.subscription_id`, `RelayMessage.Closed.message`, `RelayMessage.Ok.event_id`, `RelayMessage.Ok.accepted`, `RelayMessage.Ok.message`, `RelayMessage.Notice.message`, `RelayMessage.Auth.challenge`, preserving unboxed `Event` and `event_id`) with round-trip and malformed-frame unit tests (depends on T001, T005)
- [x] T007 [P] Extract single-owner `FilterIndex<K>` into `crates/fava-primitives/src/filter_index.rs` (export from `crates/fava-primitives/src/lib.rs`) per `contracts/primitives.md` §1.3 and `data-model.md` §1.3 (`FilterIndex<K>` with `specs/009`'s `filter.matches_nothing()` empty-anchor fix, `matching`, and slot-preserving `matching_slots`) with selectivity and empty-filter unit tests
- [x] T008 [P] Implement single-owner Nostr event lifecycle rules in `crates/fava-event-model/src/rules.rs` (export from `crates/fava-event-model/src/lib.rs`) per `contracts/primitives.md` §2.1 and `data-model.md` §1.4 (`VerifyTrust`, `AdmissionOutcome`, `verify_event`, `deletion_targets` with `specs/010` replaceable `a`-tag normalization, `supersedes`, `check_lifecycle_gate` including `exists: bool` and same-ID replaceable `Duplicate` handling) with unit tests
- [x] T009 Update `crates/fava-relay/src/wire.rs` to re-export `fava_primitives::wire` and update all in-repo `RelayMessage.Ok.message` (`String` per `data-model.md` §1.2) callers across `crates/fava-relay/{src/,tests/,README.md}`, `crates/fava-transport-mock/src/`, `crates/fava-transport-websocket/{src/,tests/,README.md}`, `crates/fava-publications/src/`, `crates/fava-subscriptions/src/lib.rs`, `crates/fava-relay-pools/src/lib.rs`, `crates/fava-simple-groups/{src/,tests/}`, `crates/fava/{src/uniffi/tests.rs,tests/}`, and `examples/fava-repl/modules/{fava_relay/traffic.rs,fava_profile/profile_card.rs,fava_simple_groups/group_list.rs}` (depends on T006)
- [x] T010 [P] Update `crates/fava-event-store/src/lib.rs` and BDD tests (`crates/fava-event-store/tests/bdd.rs`, `crates/fava-event-store/tests/read_visible.rs`, `crates/fava-event-store/tests/features/{failure_isolation_and_total_peek,query_semantics,read_visibility}.feature`) per `contracts/primitives.md` §3.1 and `data-model.md` §2.1: introduce `CacheError`, return `Result<_, CacheError>` on `EventCache.query`, `EventCache.latest`, `EventCache.is_deleted`, `EventCache.count`, add `EventCache.flush` / `EventStore::flush`, add shared `resolve_deletions`, update `EventCache.write` (`Pending::insert`, `Write::record_ids`, and `EventStore::write` early-return guard) to hard-delete `change.replaces`, delete `EventCache::versions` and `restored` on `StoreBackend.stop` / `EventCache.stop`, and remove replaced-row post-filtering in `EventStore::query` while retaining `deleted_before` cutoff checks
- [x] T011 [P] Update `crates/event-store/sqlite/src/lib.rs`, `crates/event-store/sqlite/src/records.rs`, and `crates/event-store/sqlite/tests/bdd.rs` per `contracts/primitives.md` §3.1 and `data-model.md` §2.1: add nullable `events.expires_at` (`BLOB`, 8-byte big-endian `u64` via `values::timestamp`) and filter `expires_at IS NULL OR expires_at >= ?` before `LIMIT`, hard-delete `change.replaces` in `SqliteStoreBackend::write`, remove `restored` from `SqliteStoreBackend::stop`, and add unit tests (depends on T010)
- [x] T012 [P] Update `crates/event-store/memory/src/lib.rs`, `crates/event-store/memory/tests/bdd.rs`, and `crates/event-store/memory/tests/features/markers_and_stop.feature` per `contracts/primitives.md` §3.1 and `data-model.md` §2.1: add `MemoryStoreBackend::unbounded()` (`LruCache::unbounded()`), hard-delete `change.replaces` in `MemoryStoreBackend::write`, filter expired records before `truncate(limit)` in `MemoryStoreBackend::read`, remove `restored` from `MemoryStoreBackend::stop`, and add unit tests (depends on T010)
- [x] T013 Update `crates/fava-events/src/verify.rs`, `crates/fava-events/src/lib.rs`, `crates/fava-events/tests/bdd.rs`, and `crates/fava-events/tests/features/replaceable_ordering.feature` per `contracts/primitives.md` §4 and `data-model.md` §2.2: enforce `VerifyTrust::Untrusted` in `FavaEvents::accept` and `FavaEvents::event_callback` (removing empty-relays bypass), add explicit `FavaEvents::accept_local` and `FavaEvents::local_event_callback` (leaving `EventInput` untouched), delegate rules to `fava_event_model::rules` and deletion lookup to `fava_event_store::resolve_deletions`, drop/abort/skip cleanly on `Err(CacheError)`, skip storing `superseded` events, return `Result<Vec<EventWithRelays>, CacheError>` from `FavaEvents::query`, and implement private `Worker.displaced` (`data-model.md` §2.2) for same-session V1 restore on `stop()` (depends on T008, T010)
- [x] T014 [P] Update `crates/fava-observations/src/routing.rs`, `crates/fava-observations/src/lib.rs`, `crates/fava-observations/src/tests/`, and `crates/fava-observations/tests/bdd.rs` per `contracts/primitives.md` §1.3 and §4: delegate per-scope inverted index to `fava_primitives::FilterIndex` (`matching_slots`), return `Result<Vec<Arc<Event>>, CacheError>` from `FavaObservations::query`, and keep `FavaObservations::observe` infallible with graceful empty-backfill on cache read error (depends on T007, T013)
- [x] T015 Update in-repo client callers for `local_event_callback`, `pub use fava_event_store::CacheError` in `fava`, `QueryBuilder::get -> Result<Vec<Arc<Event>>, CacheError>` (`fava-blossom` falling through to live relay subscription on `Err`; `AcceptUserRelays::decide` mapping `Err` to `None`), and deleted `EventCache::versions` / `stop` `restored` across `crates/fava/src/{lib.rs,auth.rs,live_query_tests.rs,query_composition_tests.rs}`, `crates/fava/tests/scoped_sdk.rs`, `crates/fava-blossom/src/{server_list.rs,tests/http_tests.rs}`, `crates/fava-napplets/src/live_tests.rs`, `crates/fava-simple-groups/src/tests/{reads.rs,composition.rs}`, `crates/fava-feed/src/{tests.rs,tests/dynamic.rs}`, `examples/fava-repl/{src/engine.rs,modules/fava/mod.rs}`, and `benchmarks/fava-delivery-bench/src/main.rs` (depends on T011, T012, T013, T014)
- [x] T016 Run foundation verification (`cargo test -p fava-primitives -p fava-event-model -p fava-event-store -p fava-event-store-sqlite -p fava-event-store-memory -p fava-events -p fava-observations -p fava-relay -p fava-publications -p fava-subscriptions -p fava-transport-mock -p fava-transport-websocket -p fava -p fava-blossom -p fava-simple-groups -p fava-feed -p fava-napplets`, `cargo test --features uniffi -p fava`, and `tools/bazelw build --//:uniffi //crates/...`) to confirm zero client or Swift/UniFFI regression (depends on T009, T015)

**Checkpoint**: Unified foundation ready — all shared primitives, rules, updated BDD features, UniFFI builds, and `fava-event-store` updates are green across client crates; user story implementation can now begin.

---

## Phase 3: User Story 1 - Assemble and Run a Custom NIP-01 Relay from Composable Primitives (Priority: P1) 🎯 MVP

**Goal**: Deliver a working, composable NIP-01 WebSocket relay server in `fava-relay-server` directly over `Arc<dyn EventCache>` with zero client-only dependencies, gap-free backfill-to-live handoff, bounded post-`EOSE` memory, slow-peer isolation, and clean shutdown `flush()`.

**Independent Test**: Start `RelayServer::builder(Arc::new(EventStore::new(MemoryStoreBackend::unbounded()))).build().bind("127.0.0.1:0").await?`; run NIP-01 publish/query/replace/delete/expire/ephemeral/subscription-replace/`CLOSE`/slow-peer/10k-event bounded-memory tests over loopback WebSocket and confirm `shutdown()` flushes writes cleanly.

- [x] T017 [P] [US1] Implement single-port `hyper` HTTP/1.1 server (`hyper::server::conn::http1` + `hyper_util::rt::TokioIo` + `http` + `http-body-util`) and WebSocket upgrade dispatch (`hyper::upgrade::on` + `derive_accept_key` -> `tokio_tungstenite::WebSocketStream::from_raw_socket`, checking `Upgrade: websocket` before non-upgrade paths) in `crates/fava-relay-server/src/http.rs` per `contracts/relay-server.md` §4 (depends on T002)
- [x] T018 [P] [US1] Implement `SubscriptionHub` over `fava_primitives::FilterIndex` in `crates/fava-relay-server/src/hub.rs` per `data-model.md` §3.3 (`RelaySubscription.key`, `RelaySubscription.subscription_id`, `RelaySubscription.filters`, `RelaySubscription.phase` transitioning `Backfilling.staged` / `Backfilling.max_staged` = `256` with `CLOSED "error: backfill staging limit exceeded"` on overflow -> `Live`, dropping temporary backfill dedup `HashSet<EventId>` at `EOSE`, `sub_id` replacement, `CLOSE` removal, and non-blocking `try_send` fan-out) with unit test `bounded_memory` proving zero post-`EOSE` event ID retention (depends on T002, T007)
- [x] T019 [US1] Implement per-connection NIP-01 session loop in `crates/fava-relay-server/src/session.rs` per `data-model.md` §3.2 (`PeerConnection.id`, `PeerConnection.peer_addr`, `PeerConnection.outbound`, `PeerConnection.subscriptions`) and `contracts/relay-server.md` §4: `EVENT` (rejecting kind `22242`, checking `EventCache` existence + `fava_event_model::rules` + `fava_event_store::resolve_deletions` under `RelayServer.admission`, `EventCache::write`, `OK`, live fan-out), `REQ` (register-before-backfill, skipping storage for `limit == Some(0)` filters with default `500` cap, `EventCache::query` returning `CLOSED "error: ..."` on `Err`, `EOSE`, staged drain), `CLOSE`, malformed-frame `NOTICE`/`CLOSED`, and slow-peer disconnect on full outbound queue (depends on T006, T008, T010, T017, T018)
- [x] T020 [US1] Implement `RelayServer`, `RelayServerBuilder`, and `RelayHandle` in `crates/fava-relay-server/src/lib.rs` per `contracts/relay-server.md` §3 and `data-model.md` §3.1 (`RelayServer.store`, `RelayServer.admission`, `RelayServer.hub`, `RelayServer.peer_queue_capacity`, `RelayServer.max_message_size`, `RelayServer.shutdown`, `RelayHandle.local_addr`, `RelayHandle.url`, `RelayHandle.shutdown()` closing active connections and calling `store.flush()`) (depends on T019)
- [x] T021 [P] [US1] Create Cucumber BDD harness in `crates/fava-relay-server/tests/bdd.rs` and NIP-01 conformance scenarios in `crates/fava-relay-server/tests/features/nip01.feature` covering `EVENT` verification, `OK` outcomes (`duplicate:` for regular & replaceable, `invalid:`, `blocked:`, `error:`), hard-deleted replacements, NIP-09 `e`/`a` deletions + `ids` exclusion, backend-filtered NIP-40 expiration, ephemeral non-persistence, gap-free `REQ` backfill + `EOSE` + live (including mixed `limit: 0`), `sub_id` replacement, `CLOSE`, malformed frames, and `shutdown()` flush (depends on T020)
- [x] T022 [P] [US1] Add slow-peer isolation and 10,000+ regular/ephemeral bounded-memory stress scenarios (`SC-003`) in `crates/fava-relay-server/tests/features/resource_safety.feature` and step definitions in `crates/fava-relay-server/tests/bdd.rs` (depends on T020)

**Checkpoint**: User Story 1 (MVP) is complete and independently verifiable via `cargo test -p fava-relay-server`.

---

## Phase 4: User Story 2 - Apply Custom Write and Read Policies Around Shared Mechanics (Priority: P1)

**Goal**: Enable Khatru-style programmable relays by exposing caller-supplied `on_write`, `on_req`, and `can_read_event` policy hooks with live `ConnectionContext`.

**Independent Test**: Attach a custom `RelayPolicy` (author allowlist on write, gated `REQ`, and kind-hiding `can_read_event`) to a running `RelayServer` and verify rejected writes return `OK false` with the policy reason, rejected `REQ`s return `CLOSED` with the policy reason, and hidden events never leak in backfill or live streams.

- [x] T023 [P] [US2] Implement `RelayPolicy`, `ConnectionContext` (`data-model.md` §3.2: `ConnectionContext.id`, `ConnectionContext.peer_addr`, `ConnectionContext.challenge`, `ConnectionContext.authenticated_pubkeys`), `WriteDecision`, and `ReadDecision` in `crates/fava-relay-server/src/policy.rs` per `contracts/relay-server.md` §1 (depends on T002)
- [x] T024 [US2] Expose `RelayServerBuilder::policy` (`RelayServer.policy` per `data-model.md` §3.1) in `crates/fava-relay-server/src/lib.rs` and wire `on_write`, `on_req`, and `can_read_event` checks with live `ConnectionContext` into `crates/fava-relay-server/src/session.rs` and `crates/fava-relay-server/src/hub.rs` per `contracts/relay-server.md` §4 (depends on T020, T023)
- [x] T025 [P] [US2] Add custom write-admission, read-request, and per-event read-visibility policy BDD scenarios in `crates/fava-relay-server/tests/features/policies.feature` and step definitions in `crates/fava-relay-server/tests/bdd.rs` (depends on T024)

**Checkpoint**: User Stories 1 AND 2 both pass independently.

---

## Phase 5: User Story 3 - Authenticate Connections with Server-Side NIP-42 AUTH and Per-Connection Visibility (Priority: P2)

**Goal**: Support server-side NIP-42 authentication challenges, kind `22242` validation, multi-pubkey per-connection authenticated context visible to policies, and strict non-storage/non-broadcast of kind `22242`.

**Independent Test**: Enable `AuthConfig` on `RelayServer`, verify unique challenge on connect, verify `auth-required:` before auth, submit invalid and valid kind `22242` `AUTH` events, confirm kind `22242` is never persisted or broadcast, and verify authenticated pubkeys unlock gated writes and private reads.

- [x] T026 [P] [US3] Implement `AuthConfig` (`data-model.md` §3.4: `AuthConfig.relay_url`, `AuthConfig.freshness_window`), 32-byte `getrandom` hex challenge generation, and kind `22242` verification in `crates/fava-relay-server/src/auth.rs` per `contracts/relay-server.md` §2 (depends on T002, T008)
- [x] T027 [US3] Expose `RelayServerBuilder::auth` (`RelayServer.auth` per `data-model.md` §3.1) in `crates/fava-relay-server/src/lib.rs` and wire NIP-42 challenge issuance on connect, `ClientMessage::Auth` validation, `PeerConnection.challenge` and `PeerConnection.authenticated_pubkeys` (`data-model.md` §3.2) updates visible to `RelayPolicy`, and strict non-storage/non-broadcast of `AUTH` frames in `crates/fava-relay-server/src/session.rs` (depends on T024, T026)
- [x] T028 [P] [US3] Add server-side NIP-42 `AUTH` (valid/invalid challenges, relay URL, freshness window, multi-pubkey auth, kind `22242` isolation, `auth-required:` vs. `restricted:`) BDD scenarios in `crates/fava-relay-server/tests/features/nip42_auth.feature` and step definitions in `crates/fava-relay-server/tests/bdd.rs` (depends on T027)

**Checkpoint**: User Stories 1, 2, and 3 all pass independently.

---

## Phase 6: User Story 4 - Serve NIP-11 Relay Metadata on the Same Endpoint (Priority: P2)

**Goal**: Serve caller-configured NIP-11 JSON metadata (and CORS headers / `OPTIONS` preflight) over HTTP on the exact same address and port handling WebSocket relay upgrades.

**Independent Test**: Issue HTTP `GET` with `Accept: application/nostr+json` and `OPTIONS` preflight against a running `RelayServer` with and without `RelayInfo`, verifying `200`/`404`, `Content-Type`, and CORS headers alongside normal WebSocket sessions on the same port.

- [x] T029 [P] [US4] Implement `RelayInfo` (`data-model.md` §3.4: `RelayInfo.name`, `RelayInfo.description`, `RelayInfo.pubkey`, `RelayInfo.contact`, `RelayInfo.supported_nips` with manual `Default` `[1, 9, 11, 40]`, `RelayInfo.software`, `RelayInfo.version`, `RelayInfo.limitation`, `RelayInfo.extra`) in `crates/fava-relay-server/src/info.rs` per `contracts/relay-server.md` §2 (depends on T002)
- [x] T030 [US4] Expose `RelayServerBuilder::info` (`RelayServer.info` per `data-model.md` §3.1, auto-populating default NIPs and adding `42` when `AuthConfig` is present) in `crates/fava-relay-server/src/lib.rs` and wire HTTP `GET` (`Accept: application/nostr+json` -> `200 OK` + `Content-Type: application/nostr+json` + `Access-Control-Allow-Origin: *`, or `404` when unconfigured) and HTTP `OPTIONS` CORS preflight into `crates/fava-relay-server/src/http.rs` per `contracts/relay-server.md` §4 (depends on T017, T020, T029)
- [x] T031 [P] [US4] Add NIP-11 HTTP metadata, CORS, `404`-when-unconfigured, and same-port WebSocket coexistence BDD scenarios in `crates/fava-relay-server/tests/features/nip11.feature` and step definitions in `crates/fava-relay-server/tests/bdd.rs` (depends on T030)

**Checkpoint**: All four `fava-relay-server` capabilities (`US1`–`US4`) pass independently.

---

## Phase 7: User Story 5 - Dogfood as `fava2`'s Local Test and REPL Relay & Retire `nostr-rs-relay` (Priority: P2)

**Goal**: Wire a ~100-line `fava-local-relay` CLI binary directly over `fava-relay-server` + `fava-event-store-sqlite` / `fava-event-store-memory`, switch all local E2E and REPL relay targets onto it, and completely remove `fixtures/nostr-rs-relay/`, `nostr-rs-relay-post-bind.patch`, and `@protobuf`.

**Independent Test**: Run `//fixtures/e2e-support:ordinary-checks` and `//examples/fava-repl:...` E2E suites against `//:local-relay` and confirm zero remaining `nostr-rs-relay` or `@protobuf` references in `MODULE.bazel`, `BUILD.bazel`, `fixtures/`, and `examples/`.

- [x] T032 [US5] Implement `fixtures/local-relay/src/main.rs` per `contracts/local-relay-cli.md` §1 (`--listen`, `--dir` opening `SqliteStoreBackend` vs. `MemoryStoreBackend::unbounded()`, `--name`, `--auth`, `FAVA_E2E_READY_FIFO` `BOUND:`/`ERROR:` readiness protocol, `SIGINT`/`SIGTERM` -> `RelayHandle::shutdown()`) with smoke test (depends on T003, T020, T027, T030)
- [x] T033 [US5] Update `BUILD.bazel` (`//:local-relay` alias), `fixtures/e2e-support/BUILD.bazel`, `fixtures/e2e-support/live/BUILD.bazel`, `fixtures/e2e-support/live/run-local-relay.sh` (invoke `fava-local-relay` directly without `config.toml`), and `examples/fava-repl/BUILD.bazel` to replace `//:nostr-rs-relay` with `//:local-relay` (depends on T032)
- [x] T034 [US5] Delete `fixtures/nostr-rs-relay/`, delete `nostr-rs-relay-post-bind.patch`, and remove `bazel_dep(name = "protobuf", version = "36.2")`, `nostr-rs-relay` annotation, and `nostr_rs_relay_crates` from `MODULE.bazel` per `contracts/local-relay-cli.md` §2 (depends on T033)
- [x] T035 [P] [US5] Update `fixtures/swift-fava/README.md`, `fixtures/e2e-support/live/README.md`, and `examples/fava-repl/README.md` to reference `//:local-relay` instead of `nostr-rs-relay`
- [x] T036 [US5] Validate dogfooding end-to-end via `cargo test -p fava-local-relay`, `tools/bazelw test //fixtures/e2e-support:ordinary-checks //examples/fava-repl:...`, and verify `! rg -n "nostr-rs-relay|nostr_rs_relay_crates|@protobuf" MODULE.bazel BUILD.bazel fixtures/ examples/` (depends on T034, T035)

**Checkpoint**: Dogfooding complete and external `nostr-rs-relay` + `@protobuf` build graph completely deleted.

---

## Phase 8: Polish & Cross-Cutting Documentation / Full Verification

**Purpose**: Complete crate/product documentation, runnable doc examples, and full workspace + UniFFI + BDD validation per `quickstart.md`.

- [x] T037 [P] Write `docs/specs/relay-server.md`, link it from `docs/specs/README.md`, and add `specs/crates/fava-relay-server/spec.md` matching the workspace's per-crate BDD spec convention
- [x] T038 [P] Update `docs/specs/primitives.md`, `docs/specs/event-store.md`, `docs/specs/events.md`, `docs/specs/observations.md`, `docs/specs/relays.md`, `docs/specs/swift-bindings.md`, and `docs/specs/verification.md` to document bidirectional wire framing, `FilterIndex`, hard-deleted replacements, `expires_at` BLOB, `flush()`, `resolve_deletions`, `Result` reads, private `Worker.displaced`, and `//:local-relay`
- [x] T039 [P] Document a concise Khatru-style custom relay example in `crates/fava-relay-server/README.md` and verify it compiles via `cargo test --doc -p fava-relay-server` and `tools/bazelw test //crates/fava-relay-server:doc` (depends on T027, T030)
- [x] T040 Run all validation scenarios from `specs/017-relay-building/quickstart.md` (`tools/bazelw test //crates/...`, `tools/bazelw build --//:uniffi //crates/...`, `cargo test --workspace --exclude e2e-support`) and confirm only the expected minimal dependency delta (`httpdate` from `hyper/server`, zero duplicated `tokio-tungstenite` versions) and all 34 per-crate BDD suites passing (depends on T036, T037, T038, T039)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Phase 1 (Setup)**: `T001` first, then `T002`, `T003`, `T004` in parallel.
- **Phase 2 (Foundational)**: Depends on `T001` — **BLOCKS all user stories (`US1`–`US5`)**.
  - Parallel wave 2a: `T005`, `T007`, `T008`, `T010` (independent crates/modules).
  - Parallel wave 2b: `T006` (after `T005`), `T011` & `T012` (after `T010`), `T013` (after `T008`, `T010`).
  - Parallel wave 2c: `T009` (after `T006`), `T014` (after `T007`, `T013`).
  - Final foundational wave: `T015` -> `T016`.
- **Phase 3 (`US1` — P1 MVP)**: Depends on Phase 2 completion.
- **Phases 4–6 pure module files (`T023`, `T026`, `T029`)**: Touch distinct files (`policy.rs`, `auth.rs`, `info.rs`) and can run in parallel right after Phase 2 (`T026` also depends on `T008`).
- **Phases 4–6 wiring (`T024`, `T027`, `T030`)**: Sequential on `crates/fava-relay-server/src/lib.rs` (`T020` -> `T024` -> `T027`, and `T030` after `T017`/`T020`/`T029`).
- **Phase 7 (`US5` — P2 Dogfooding)**: Depends on `T003`, `T020`, `T027`, `T030`.
- **Phase 8 (Polish)**: `T037`–`T039` in parallel once `US1`–`US5` settle, followed by `T040` full validation.

### Parallel Execution Examples

```bash
# Phase 2 wave 2a (four independent crate modules):
Task: "T005 [P] FilterSnapshot Deserialize in crates/fava-primitives/src/filter.rs"
Task: "T007 [P] Shared FilterIndex<K> in crates/fava-primitives/src/filter_index.rs"
Task: "T008 [P] Single-owner event rules in crates/fava-event-model/src/rules.rs"
Task: "T010 [P] EventCache Result reads, flush(), resolve_deletions() in crates/fava-event-store/src/lib.rs"

# Phase 3 (US1 core modules):
Task: "T017 [P] [US1] Single-port hyper HTTP/1.1 server & WS upgrade in crates/fava-relay-server/src/http.rs"
Task: "T018 [P] [US1] SubscriptionHub over FilterIndex in crates/fava-relay-server/src/hub.rs"

# Phases 4, 5, and 6 standalone module files (no shared file edits):
Task: "T023 [P] [US2] RelayPolicy & ConnectionContext in crates/fava-relay-server/src/policy.rs"
Task: "T026 [P] [US3] AuthConfig & kind 22242 verification in crates/fava-relay-server/src/auth.rs"
Task: "T029 [P] [US4] NIP-11 RelayInfo in crates/fava-relay-server/src/info.rs"
```

---

## Implementation Strategy

### MVP First (Phases 1–3: Foundation + User Story 1)
1. Complete Phase 1 (Setup) and Phase 2 (Foundational shared primitives & unified `fava-event-store`).
2. Complete Phase 3 (`US1`: working NIP-01 WebSocket relay over `fava-event-store` with slow-peer isolation and bounded memory).
3. **STOP and VALIDATE**: Run `cargo test -p fava-relay-server` and foundation client + UniFFI suites.

### Incremental Delivery
1. **MVP (`US1`)**: Composable NIP-01 relay server over `fava-event-store`.
2. **Khatru Policy UX (`US2`)**: Custom `on_write`, `on_req`, and `can_read_event` hooks.
3. **Auth & Discovery (`US3` + `US4`)**: Server NIP-42 `AUTH` + per-connection visibility, and same-port NIP-11 HTTP metadata.
4. **Dogfooding & Cleanup (`US5`)**: Switch `fava2` E2E/REPL tests onto `fixtures/local-relay` and delete `nostr-rs-relay` + `@protobuf`.
5. **Polish (Phase 8)**: Finalize `docs/specs/` and run full workspace + UniFFI + 34-suite BDD validation.
