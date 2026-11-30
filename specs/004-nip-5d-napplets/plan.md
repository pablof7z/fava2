# Implementation Plan: NIP-5D Read-Only Manifest Resolution

- **Branch**: `nip-5d-napplets`
- **Date**: 2026-11-30
- **Input**: [Feature specification](spec.md), [Research](research.md), [Data model](data-model.md)

## Summary

Add a focused, Rust-only protocol crate `fava-napplets` (`crates/fava-napplets`) that owns NIP-5D manifest kinds (`5129`, `15129`, `35129`), pure manifest decoding, typed napplet references, capability compatibility checking, and live/filtered manifest resolution composed over `fava`. Keep `fava`, `fava-primitives`, and Blossom completely decoupled from NIP-5D.

## Technical Context

| Area | Plan |
|---|---|
| Language and build | Rust `1.99.1` (edition `2024`), Bazel via `tools/bazelw` + Cargo workspace |
| Crate path & name | `crates/fava-napplets` (`fava-napplets` / `fava_napplets`) |
| Normal dependencies | `fava`, `fava-primitives`, `url` (all existing workspace dependencies) |
| Dev dependencies | `fava-event-builder`, `fava-event-store`, `fava-event-store-memory`, `fava-publications`, `fava-relay`, `fava-relay-pools`, `fava-routing`, `fava-test-support`, `fava-transport-mock`, `tokio` |
| Bindings | Rust-only (no `uniffi` feature in Option A) |
| Validation | Unit tests (all tag rules + canonical vectors), live mock-transport integration tests (all 3 kinds, replacement, deletion, relay hints, author discovery, teardown), rustdoc tests (`tools/bazelw test //crates/fava-napplets:...`), full workspace build (`tools/bazelw build //...`), and `cargo test -p fava-napplets` |

## Constitution Check

| Principle | Check |
|---|---|
| I. Human Decisions Govern Behavior | Directly executes Option A selected in `.specify/assessments/nip-5d-napplets/decision.md` (`go`). Agent choices (crate name `fava-napplets`, exact Rust API, permissive empty `content`) recorded as numbered assumptions in `docs/specs/napplets.md`. |
| II. One Owner per Concern | `fava-napplets` owns NIP-5D manifest kinds and tag meaning only. `fava` and `fava-primitives` know nothing of NIP-5D. `fava-events` owns signature/ID verification, replacement, and deletion. `fava-nip19` owns Bech32. Blossom stays in `blossom-support`. |
| III. One Way to Do a Thing | One decoder (`NappletManifest::from_event`), one filter builder (`NappletRef::filter` / `manifest_filter`), one live query trait (`FavaNapplets` returning `fava::LiveQuery<NappletManifest>` so routing, relay hints, exclusive relays, cache-only reads, sorting, and request inspection all go through `fava`'s single native door). |
| IV. Build the Smallest Sound Design | Reuses `fava_primitives::ParseError`, `Coordinate`, `EventId`, `PublicKey`, `Timestamp`, `Tag`, and `fava::LiveQuery`/`Filter`/`Values`. No custom subscription wrapper, no relay-list wrapper, no hardcoded NAP/archetype allowlists, no polling. |
| V. Prefer Clean Breaks to Technical Debt | Clean greenfield crate pinned to `nostr-protocol/nips#2303` commit `15b70445009c0eda10e71afea9426d4d21c77577` with zero legacy NIP-5A manifest shims or compatibility aliases. |

All five constitution principles pass.

## Proposed Public API Surface (`crates/fava-napplets`)

```rust
pub const KIND_NAPPLET_SNAPSHOT: u16 = 5129;
pub const KIND_NAPPLET_ROOT: u16 = 15129;
pub const KIND_NAPPLET_NAMED: u16 = 35129;

pub enum NappletKind { Snapshot, Root, Named }
impl NappletKind { pub const fn as_u16(self) -> u16; }
impl TryFrom<u16> for NappletKind { type Error = ParseError; }

pub enum NappletRef {
    Snapshot(EventId),
    Root(PublicKey),
    Named { author: PublicKey, identifier: String },
}
impl NappletRef {
    pub const fn snapshot(id: EventId) -> Self;
    pub const fn root(author: PublicKey) -> Self;
    pub fn named(author: PublicKey, identifier: impl Into<String>) -> Result<Self, ParseError>;
    pub const fn kind(&self) -> NappletKind;
    pub fn filter(&self) -> Filter;
}
impl TryFrom<Coordinate> for NappletRef { type Error = ParseError; }

pub struct NappletManifest { /* fields per data-model.md */ }
impl NappletManifest {
    pub fn from_event(event: &Event) -> Result<Self, ParseError>;
    pub fn d_tag(&self) -> &str;
    pub fn reference(&self) -> NappletRef;
    pub fn coordinate(&self) -> Option<Coordinate>;
    pub fn missing_capabilities<S: AsRef<str>>(
        &self,
        available: impl IntoIterator<Item = S>,
    ) -> Vec<&str>;
    pub fn is_supported_by<S: AsRef<str>>(
        &self,
        available: impl IntoIterator<Item = S>,
    ) -> bool;
}

pub struct NappletIntent { pub identity: String, pub params: Vec<String> }
pub struct NappletIcon { pub sha256: String, pub mime_type: String }
pub struct NappletDimensions { pub width: u32, pub height: u32 }
pub struct NappletMedia {
    pub sha256: String,
    pub mime_type: Option<String>,
    pub dimensions: Option<NappletDimensions>,
    pub size: Option<u64>,
    pub duration: Option<std::time::Duration>,
    pub alt: Option<String>,
}
pub struct NappletSourceArchive { pub url: String, pub sha256: String, pub mime_type: String }

/// Filter matching all three NIP-5D manifest kinds (`5129`, `15129`, `35129`).
pub fn manifest_filter() -> Filter;

/// NIP-5D manifest queries on `Fava`: `use fava_napplets::FavaNapplets;`.
pub trait FavaNapplets {
    /// Live query resolving a single napplet reference.
    /// Chain `.on_relays(hints)` or `.only_on_relays(...)` as needed, then `.start()`.
    fn napplet(&self, reference: &NappletRef) -> LiveQuery<NappletManifest>;

    /// Live query resolving all valid napplet manifests authored by `authors`.
    fn napplets_by(&self, authors: impl Values<PublicKey>) -> LiveQuery<NappletManifest>;
}
impl FavaNapplets for Fava { ... }
```

## Project Structure

### New Crate
- `crates/fava-napplets/Cargo.toml`
- `crates/fava-napplets/BUILD.bazel` (`rust_library` `:lib`, `rust_doc_test` `:doc`, `rust_test` `:tests`)
- `crates/fava-napplets/README.md` (concise owner statement + working doctest examples, included via `#![doc = include_str!("../README.md")]`)
- `crates/fava-napplets/src/lib.rs` (kind constants, `NappletKind`, `NappletRef`, `manifest_filter`, `FavaNapplets` trait + `impl FavaNapplets for Fava`, re-exports)
- `crates/fava-napplets/src/manifest.rs` (`NappletManifest`, `NappletIntent`, `NappletIcon`, `NappletMedia`, `NappletDimensions`, `NappletSourceArchive`, pure decoding & capability helpers)
- `crates/fava-napplets/src/media.rs` (NIP-92 `key value` parsing for `screenshot`/`preview` and `std::time::Duration` decimal parser)
- `crates/fava-napplets/src/source.rs` (`source`, `source-commit`, `source-archive` parsers)
- `crates/fava-napplets/src/tests.rs` (comprehensive pure decoding unit tests covering all NIP-5D rules and edge cases)
- `crates/fava-napplets/src/live_tests.rs` (live resolution tests with `fava-transport-mock`: all 3 kinds, additive relay hints, exclusive relays, replaceable/addressable updates, NIP-09 deletion retraction, invalid replacement retraction, author discovery, empty author set, cache query, teardown on drop)

### Workspace & Documentation Updates
- `Cargo.toml` — add `"crates/fava-napplets"` to `[workspace].members` and `fava-napplets = { path = "crates/fava-napplets" }` to `[workspace.dependencies]`.
- `Cargo.lock` — update lockfile so Bazel's `crate.from_cargo` indexes `fava-napplets`.
- `docs/specs/napplets.md` — new area spec (`Requested`, `Assumptions`, `Design` per `docs/specs/meta/documentation.md`).
- `docs/specs/README.md` — add `fava-napplets` to the spec index.
- `docs/specs/boundaries.md` — add `fava-napplets` to the Owner Map table and kind-ownership paragraph.
- `docs/specs/protocols.md` — mention `fava-napplets` alongside `fava-follows`, `fava-profile`, and `fava-simple-groups`.
- `docs/EXPLICIT_REQUIREMENTS.md` — only update if there is a verbatim user requirement to record (keep agent design assumptions strictly in `docs/specs/napplets.md` per `docs/specs/meta/requirements.md`).
