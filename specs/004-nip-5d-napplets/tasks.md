# Tasks: NIP-5D Read-Only Manifest Resolution

**Input**: [Spec](spec.md), [Plan](plan.md), [Research](research.md), [Data model](data-model.md)

## Phase 1 — Setup & Workspace Wiring

- [x] T001 Create `crates/fava-napplets/Cargo.toml` and `crates/fava-napplets/BUILD.bazel` (`:lib`, `:doc`, `:tests` targets, Rust-only, no `uniffi`) following `crates/fava-nip49/BUILD.bazel` and `crates/fava-follows/BUILD.bazel`.
- [x] T002 Register `crates/fava-napplets` in root `Cargo.toml` (`[workspace].members` and `[workspace.dependencies]`) and update `Cargo.lock` so both Cargo and Bazel's `crate_universe` resolve the new crate.

## Phase 2 — Foundation & Pure Manifest Decoding (US1 & US3 — P1/P2)

**Goal**: Implement NIP-5D kinds, typed references, pure manifest decoding, and local capability compatibility checking.

**Independent validation**: `tools/bazelw test //crates/fava-napplets:tests` unit tests pass without relays or Tokio runtime.

- [x] T003 [US1] Implement NIP-92 `key value` media parsing (`screenshot`, `preview`, `NappletMedia`, `NappletDimensions`, exact decimal-seconds `std::time::Duration` parser) in `crates/fava-napplets/src/media.rs`.
- [x] T004 [US1] Implement source metadata parsing (`source` URL/scp-like validation, `source-commit` 40/64 hex with `source` dependency, `source-archive` HTTPS/no-userinfo/no-fragment/sha256/MIME) in `crates/fava-napplets/src/source.rs`.
- [x] T005 [US1] [US3] Implement `NappletManifest`, `NappletIntent`, `NappletIcon`, `NappletManifest::from_event`, `d_tag`, `reference`, `coordinate`, `missing_capabilities`, and `is_supported_by` in `crates/fava-napplets/src/manifest.rs`.
- [x] T006 [US1] Implement `KIND_NAPPLET_SNAPSHOT`, `KIND_NAPPLET_ROOT`, `KIND_NAPPLET_NAMED`, `NappletKind`, `NappletRef` (with `snapshot`, `root`, `named`, `kind`, `filter`, `TryFrom<Coordinate>`), and `manifest_filter` in `crates/fava-napplets/src/lib.rs`.
- [x] T007 [US1] [US3] Write comprehensive unit tests in `crates/fava-napplets/src/tests.rs` covering: canonical `5D.md` example; kinds `5129`/`15129`/`35129`; `x` cardinality & lowercase-hex rejections; `d` tag rules per kind; empty and plain-text `content`; `R`/`O` deduplication, preservation of unknown domain names, and `missing_capabilities`/`is_supported_by`; `z` and `i` parsing and malformed `i` skipping; `server` deduplication; `icon` MIME/hash/cardinality ignore rules (including SVG rejection); `screenshot` order preservation, NIP-92 spacing, repeated/malformed field drops, and `preview` single-tag + `duration` rules; `source`/`source-commit`/`source-archive` formats and ignore rules; `a`/`A` lineage on `5129` only; raw `tags` preservation; `NappletRef` constructors and `TryFrom<Coordinate>` edge cases.

## Phase 3 — Live Resolution & Author Discovery (US2 & US4 — P1/P3)

**Goal**: Compose `FavaNapplets` over `fava::LiveQuery` for single-reference resolution and reactive author discovery.

**Independent validation**: Live mock-transport tests verify REQs, relay hints, replacements, NIP-09 deletions, invalid replacements, cache-only queries, reactive author discovery, and `CLOSE` on drop.

- [x] T008 [US2] [US4] Implement `FavaNapplets` (`napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>` and `napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>`) for `fava::Fava` in `crates/fava-napplets/src/lib.rs`.
- [x] T009 [US2] [US4] Write live integration tests in `crates/fava-napplets/src/live_tests.rs` using `fava-transport-mock` covering: resolving `5129` snapshot with additive `.on_relays(hints)`; resolving `15129` root and following a newer replaceable update; resolving `35129` named and following a newer addressable update; retracting a manifest upon NIP-09 deletion; retracting a manifest when superseded by an invalid replacement; one-shot local cache lookup via `fava.query(reference.filter()).get()`; discovering manifests via `fava.napplets_by(...)` with static and reactive `Live<BTreeSet<PublicKey>>` (including empty author set producing no REQ and filtering out non-manifest/invalid events); and verifying relay `CLOSE` when the subscription and live handles drop.

## Phase 4 — Documentation, Doctests & Full Verification

- [x] T010 Write `crates/fava-napplets/README.md` with a concise (<20 words) owner statement and real compiling/running doctest examples (`#![doc = include_str!("../README.md")]`) covering decoding, live resolution with relay hints, and capability checks.
- [x] T011 Reconcile repository specs: add `docs/specs/napplets.md` (with `Requested`, numbered `Assumptions` pinning `nostr-protocol/nips#2303` commit `15b70445009c0eda10e71afea9426d4d21c77577`, and `Design`), update `docs/specs/README.md`, add `fava-napplets` to the Owner Map and kind ownership in `docs/specs/boundaries.md`, and update `docs/specs/protocols.md`.
- [x] T012 Run full verification gates in `/Users/pablofernandez/Work/fava2-nip-5d-napplets`:
  - `tools/bazelw test //crates/fava-napplets:...` (unit tests, live tests, and doctests)
  - `tools/bazelw build //...` (workspace-wide compilation)
  - `cargo test -p fava-napplets` and `cargo clippy -p fava-napplets --all-targets -- -D warnings`
  - Verify `fava` and `fava-primitives` have zero dependencies on or references to `fava-napplets` or NIP-5D.

## Dependencies & Execution Order

- T001 -> T002 (workspace wiring must exist before compiling tests).
- T003, T004 can be written in parallel, feeding into T005 and T006; T007 validates all of Phase 2.
- T008 builds on T005–T006; T009 validates Phase 3.
- T010 and T011 can run after T008–T009 stabilize the public API; T012 is the final verification gate.
