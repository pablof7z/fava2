[← Top](../README.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Domain: Historical Deleted Crates

Audit of four deleted NMP crate groups (`nmp-blossom`, `nmp-ownership`/`nmp-audit`, `nmp-network-policy`, `nmp-ffi`/`nmp-cli`/`nmp-parity`) against `fava-blossom`, `docs/specs/boundaries.md`, `fava-uniffi`, `fava-uniffi-macros`, and `fava-cli`.

**Contents:** [1. Crate Groups](#1-crate-groups) · [2. Plan 013 Rollup](#2-plan-013-rollup) · [3. Owner Decision](#3-owner-decision) · [4. Rejected & Deferred](#4-rejected--deferred) · [5. Phase 3 Corrections](#5-phase-3-corrections)

---

## 1. Crate Groups

Full per-group breakdown: [crates/nmp-historical.md](../crates/nmp-historical.md).

| Deleted NMP Group | Pre-Deletion Head | `fava2` Counterparts | Verdict |
|---|---|---|---|
| `nmp-blossom` (+ `nmp-asset`, `nmp-media`, `nmp-nip68`) | `de352810~1` (deleted 2026-08-19) | `fava-blossom` | `fava-blossom` is far more complete (adds BUD-03 `10063` + streaming download fallback); adopt upload hash check & connect timeout ([Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)). |
| `nmp-ownership` + `nmp-audit` | `aac400fa~1` (deleted 2026-07-27) | `docs/specs/boundaries.md`, crate dep graph, `pub const KIND_*` | Never revive opt-in claim registry; propose non-evadable `fava-cli ownership` derived from `cargo metadata` + source scan ([decisions.md](../decisions.md)). |
| `nmp-network-policy` | `191d4a3e~1` (deleted 2026-08-13) | Deliberately absent ([routing.md](../../../specs/routing.md#L909) A25) | Zero action now; user explicitly rejected local/127.0.0.1 filtering on 2026-09-24 (`140/transcript^830`). |
| `nmp-ffi`, `nmp-cli`, `nmp-parity` | `d86af283~1`, `811b447f~1` (deleted 2026-08-19) | `fava-uniffi`, `fava-uniffi-macros`, `fava-cli` | ~24× smaller (694 vs 16,485+ LOC) with zero `Ffi*` mirrors; fix `bindgen_config` external `uniffi.toml` bug & atomic output staging ([Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md)). |

---

## 2. Plan 013 Rollup

All four implementation items land in [Plan 013 (`013-blossom-cli-and-e2e-hardening`)](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md):

| # | Crate | Bug / Gap | `fava2` Location | Minimal Fix | Scope |
|---|---|---|---|---|---|
| 1 | `fava-blossom` | `PUT /upload` returns `BlobDescriptor` without verifying `descriptor.sha256 == local_sha256` | `crates/fava-blossom/src/upload.rs:265-270` | Return `BlossomError::InvalidResponse` on mismatch (keeps UniFFI `flat_error` enum unchanged; matches `download.rs:410-422`). | **S** |
| 2 | `fava-blossom` | Shared `reqwest::Client::new()` sets no `connect_timeout` (~75 s OS SYN stall before download fallback tries server 2) | `crates/fava-blossom/src/lib.rs:90-94` | Set `.connect_timeout(Duration::from_secs(10))` — **not** overall `.timeout(...)` (which breaks streaming). | **S** |
| 3 | `fava-cli` | `bindgen_config` filters `package.source.is_none()`, silently skipping all 6 `fava-*` `uniffi.toml` files (`omit_argument_labels`, `package_functions`) for external git/registry apps | `crates/fava-cli/src/swift.rs:180-200` | Scope to the native crate's resolved dependency graph, include packages with `uniffi.toml`, deduplicate normalized crate names, add git-`source` unit test. | **S** |
| 4 | `fava-cli` | `package()` runs `remove_dir_all(out)` before `generate()` and `create_xcframework()`, destroying the prior package on error | `crates/fava-cli/src/swift.rs:42-68` | Stage `Sources/`, `FavaFFI.xcframework`, and `Package.swift` in a sibling temp dir and swap on success. | **S** |

---

## 3. Owner Decision

Tracked in [decisions.md](../decisions.md):

- **`fava-cli ownership` (`docs/specs/boundaries.md:1361-1364` A3):** User asked for a compile-true `"what does each crate own"` CLI report on 2026-06-30 ([boundaries.md](../../../specs/boundaries.md#L183-L187)). The hand-edited owner map at `docs/specs/boundaries.md:1416-1458` has already drifted by **10** omitted workspace crates (`fava-blossom`, `fava-profile`, `fava-publications-store-memory`, `fava-uniffi`, `fava-uniffi-macros`, `fava-uniffi-bench`, `fava-cli`, `fava-delivery-bench`, `fava-test-support`, `fava-transport-mock`) and still lists unbuilt `fava-router-hints`.
- **Proposed shape (Scope S–M):** Subcommand on `fava-cli` (`crates/fava-cli/src/main.rs`) deriving every row directly from `cargo metadata` (non-evadable workspace list + non-test internal `fava-*` edges), README first paragraph, and non-test `pub const KIND_*` scans — zero new crates, zero opt-in macros, zero routing coupling.

---

## 4. Rejected & Deferred

| Item | Status | Reason / Evidence |
|---|---|---|
| `nmp-blossom` post-sign `SignedAuthorization::validate` | **Rejected** | Authorless `EventBuilder` removes TOCTOU; user forbade verifying our own signer ([boundaries.md](../../../specs/boundaries.md#L1103)). |
| `nmp-asset` / `nmp-media`, 4 error enums, hardcoded caps, `redirect::Policy::none()`, `no_proxy()`, `NonRootPath`, BUD-04 `PUT /mirror` | **Rejected** | Invented caps/wrappers break real CDNs/proxies/reverse proxies; `PUT /mirror` out of scope ([blossom.md](../../../specs/blossom.md#L189-L191) A12). |
| `nmp-ownership` central `KindClaim`/`RoutePolicy` registry, `nmp-audit`, `declare_crate!` macro | **Rejected** | Zero runtime consumers, trivially evadable, violates protocol-blind core (`aac400fa`; `15998/transcript^58-224`; [boundaries.md](../../../specs/boundaries.md#L245-L265)). |
| `nmp-network-policy` Hickory DNS, rebinding checks, `Declarer` provenance | **Rejected** | ~5,030 LOC SSRF over-indexing (`17541/transcript^12203`, `191d4a3e`); user ruled no local-relay filtering ([routing.md](../../../specs/routing.md#L642-L651) A25). |
| Centralized `nmp-ffi` (71 `Ffi*` mirrors), `RowPullPhase` 8-state FSM, per-op callback OS threads, `.nmp.toml` / `features.toml`, `nmp-parity` | **Rejected** | Superseded by decentralized `#[cfg(feature = "uniffi")]` on owning Rust types, `Listening` push guards, and plain Cargo dependencies (`fd839931`; [swift-bindings.md](../../../specs/swift-bindings.md#L168-L170)). |
| `fava-cli swift` `lipo` grouping for multi-arch same-platform slices | **Deferred** | Apple Silicon defaults (`aarch64-apple-{ios,ios-sim,darwin}`) don't collide; add `lipo` only if Intel simulator or universal macOS is needed (`crates/fava-cli/src/swift.rs:255-277`). |

---

## 5. Phase 3 Corrections

Enforced in [nmp-historical.md](../crates/nmp-historical.md) (full ledger in [verification.md](../verification.md)):

- **Owner-map drift count corrected from 9 to 10:** `docs/specs/boundaries.md:1416-1458` also omits `fava-publications-store-memory` (in addition to the 9 crates listed in the draft audit).
- **`bindgen_config` implementation guard:** Filtering by `uniffi.toml` presence must scope to `native`'s resolved dependency graph (or deduplicate normalized crate names) so two versions of a third-party registry crate cannot emit duplicate `[crate-roots]` TOML keys.
