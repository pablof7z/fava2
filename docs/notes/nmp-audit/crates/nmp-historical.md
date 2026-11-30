[← Top](../README.md) | [← Historical Crates](../domains/historical-crates.md) | [Decisions](../decisions.md) | [Verification](../verification.md)

# Crate Audit: Historical Deleted NMP Crates

- **Sources (pre-deletion heads in `/Users/pablofernandez/Work/nmp`):** `nmp-blossom` (`de352810~1`), `nmp-ownership` + `nmp-audit` (`aac400fa~1`), `nmp-network-policy` (`191d4a3e~1`), `nmp-ffi` (`d86af283~1`) & `nmp-cli` (`811b447f~1`)
- **`fava2` counterparts:** `fava-blossom`, `docs/specs/boundaries.md`, `fava-uniffi`, `fava-uniffi-macros`, `fava-cli`
- **Verdict:** 4 focused fixes in [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md); 1 CLI ownership subcommand decision in [decisions.md](../decisions.md); zero revival of deleted NMP subsystems.

**Contents:** [1. Actionable Summary](#1-actionable-summary) · [2. `nmp-blossom`](#2-nmp-blossom-vs-fava-blossom) · [3. `nmp-ownership`](#3-nmp-ownership--nmp-audit-vs-boundariesmd-a3) · [4. `nmp-network-policy`](#4-nmp-network-policy-vs-fava2) · [5. `nmp-ffi` & `nmp-cli`](#5-nmp-ffi--nmp-cli-vs-fava-uniffi--fava-cli) · [6. Phase 3 Corrections](#6-phase-3-corrections)

---

## 1. Actionable Summary

| # | Crate / Area | Finding | `fava2` Location | NMP Reference | Scope | Destination |
|---|---|---|---|---|---|---|
| 1 | `fava-blossom` | `PUT /upload` skips `descriptor.sha256 == local_sha256` verification | `crates/fava-blossom/src/upload.rs:265-270` | `de352810~1:crates/nmp-blossom/src/client.rs:710-717` | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) |
| 2 | `fava-blossom` | Shared `reqwest::Client::new()` sets no `connect_timeout` (~75 s SYN stall before fallback) | `crates/fava-blossom/src/lib.rs:90-94` | `de352810~1:crates/nmp-blossom/src/client.rs:615-621` | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) |
| 3 | `fava-cli` | `bindgen_config` filters `package.source.is_none()`, dropping all 6 `fava-*` `uniffi.toml` files for git/registry consumers | `crates/fava-cli/src/swift.rs:180-200` | `crates/fava-cli/swift_visibility_test.rs:21-80` | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) |
| 4 | `fava-cli` | `package()` calls `remove_dir_all(out)` before `generate()` / `create_xcframework()` | `crates/fava-cli/src/swift.rs:42-68` | `811b447f~1:crates/nmp-cli/src/prepare.rs:89-152` | **S** | [Plan 013](../../../../specs/013-blossom-cli-and-e2e-hardening/plan.md) |
| 5 | `fava-cli` / [boundaries.md](../../../specs/boundaries.md) A3 | Non-evadable `fava-cli ownership` report (`cargo metadata` + `pub const KIND_*` + README first paragraph); owner map already omits **10** crates | `docs/specs/boundaries.md:1361-1364, 1416-1458` | `15847/transcript` (`019f1771`); `aac400fa` | **S–M** | [decisions.md](../decisions.md) |

---

## 2. `nmp-blossom` vs `fava-blossom`

- **Origin & deletion:** Requested 2026-06-03 ([blossom.md](../../../specs/blossom.md#L12-L24)); NMP built 4 crates (`nmp-asset`, `nmp-blossom`, `nmp-media`, `nmp-nip68`), 3 FFI modules, 838-LOC `Blossom.swift`, and 863-LOC `Blossom.kt` — yet never implemented BUD-03 kind `10063` or `GET /<sha256>` downloads. Deleted in `de352810` (2026-08-19, `10794/transcript^2`, `19589/transcript^463`: clearing broken code, not rejecting the feature). Re-entered `fava2` on 2026-11-30 (`c501853a`, [blossom.md](../../../specs/blossom.md#L54-L62)).
- **Plan 013 fixes:**
  1. **Upload hash verification (`crates/fava-blossom/src/upload.rs:265-270`):** Reject `descriptor.sha256 != sha256` with `BlossomError::InvalidResponse` (keeps UniFFI `flat_error` enum at `crates/fava-blossom/src/error.rs:11-33` unchanged; matches `download.rs:410-422`).
  2. **Connect timeout (`crates/fava-blossom/src/lib.rs:90-94`):** Replace `reqwest::Client::new()` with `reqwest::Client::builder().connect_timeout(Duration::from_secs(10)).build()` so sequential download fallback (`download.rs:238-266`) does not stall ~75 s on a blackholed server. Never set overall `.timeout(...)` (breaks large streaming transfers).
- **Low-impact observations (do not change unprompted):** `ServerUrl` accepts userinfo (consistent with `fava-primitives::RelayUrl`); missing `BlobDescriptor.uploaded` defaults to epoch 0 (`types.rs:470-471`) instead of `Option<Timestamp>`; `STANDARD` base64 in `Authorization` (`auth.rs:75`) matches BUD-01/BUD-02 (better than NMP's `URL_SAFE_NO_PAD`).
- **Rejected from `nmp-blossom`:** Post-sign `SignedAuthorization::validate` re-checking our own signer (`d6e4e459`; eliminated by authorless `EventBuilder`, forbidden by [boundaries.md](../../../specs/boundaries.md#L1103)); `nmp-asset`/`nmp-media` wrappers; 4 error enums; hardcoded size caps (`65536` / `1 MiB`); `redirect(Policy::none())` (breaks CDNs); `no_proxy()`; `NonRootPath` rejection (breaks path-prefixed deployments); BUD-04 `PUT /mirror` ([blossom.md](../../../specs/blossom.md#L189-L191) A12).
- **Where `fava-blossom` is better:** Full BUD-03 kind `10063` `ServerList` on `fava-nip51::List` + `Live<Option<ServerList>>` + multi-server `GET /<sha256>` fallback; 64 KiB streaming uploads/downloads (`DownloadChunk::Reset`) + `CancellationToken` bridged to Swift `withTaskCancellationHandler` (vs `blob.to_vec()`); 1 crate + 335-LOC Swift vs 4 crates + 838-LOC Swift.

---

## 3. `nmp-ownership` & `nmp-audit` vs `boundaries.md` A3

- **Two failed NMP incarnations:**
  1. *v1 (2026-06-30, `15847/transcript^222-465`):* `declare_crate!` macro + `nmp crate-ownership`. Within 24 hours (`15998/transcript^5-224`), `audit --deny` passed green (`64 crates, 166 claims`) while `nmp-core` held a duplicate kind-0 cache and `nmp-content` implemented unclaimed kind 30023.
  2. *v2 (`80d93129`, deleted `aac400fa` on 2026-07-27):* Routing-entangled `KindClaim`/`RoutePolicy`/`ClaimSet` + `nmp-audit` checking only crates depending on `nmp-ownership`. Deleted because zero runtime code consumed it, omitting the dep evaded the audit (`17183/transcript^7429`), and centralizing kind policies violates protocol-blind core ([boundaries.md](../../../specs/boundaries.md#L245-L265)).
- **Live drift in `fava2`:** [boundaries.md](../../../specs/boundaries.md#L1361-L1364) (A3) records the open 2026-06-30 ask ([boundaries.md](../../../specs/boundaries.md#L183-L187)). The hand-edited owner map (`boundaries.md:1416-1458`) already omits **10** workspace crates:
  `fava-blossom`, `fava-profile`, `fava-publications-store-memory`, `fava-uniffi`, `fava-uniffi-macros`, `fava-uniffi-bench`, `fava-cli`, `fava-delivery-bench`, `fava-test-support`, `fava-transport-mock` — and still lists unbuilt `fava-router-hints` (`boundaries.md:1439`).
- **Owner decision ([decisions.md](../decisions.md)):** Add `fava-cli ownership` (`crates/fava-cli/src/main.rs`) with zero new crates and zero opt-in macros, deriving every row from: (1) `cargo metadata` (every workspace crate + non-test internal `fava-*` edges), (2) README first paragraph / `Cargo.toml` description, and (3) non-test `src/` scans for `pub const KIND_*` flagging duplicates (`fava-cli ownership | grep kind:9 | grep fava-simple-groups`).

---

## 4. `nmp-network-policy` vs `fava2`

- **Origin & deletion:** Built in `67808f9d` (702 LOC + Hickory DNS + post-DNS rebinding checks + `Declarer`/`OnionReachability` provenance). On 2026-08-12 (`17541/transcript^12203`, [routing.md](../../../specs/routing.md#L131-L138)), Pablo rejected SSRF over-indexing (*"this all sounds so YAGNI to me, ngl"*) and merged `191d4a3e` deleting ~5,030 LOC (`17697/transcript^2158-2164`).
- **Explicit `fava2` ruling (2026-09-24, `140/transcript^830`, [routing.md](../../../specs/routing.md#L642-L651), [L909](../../../specs/routing.md#L909) A25):**
  > *"I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space"*
- **Verdict:** **Zero action now.** If ever revisited, use a ~20-line literal-host filter in `fava-router-outbox` for other authors' kind-10002 hints — never a custom DNS / rebinding subsystem.

---

## 5. `nmp-ffi` & `nmp-cli` vs `fava-uniffi` / `fava-cli`

- **Origin & deletion:** NMP built centralized `nmp-ffi` (13,171 LOC; 4,194 LOC in `convert.rs`, 71 `Ffi*` mirrors), `nmp-cli` (3,314 LOC; `.nmp.toml` + `features.toml`), `nmp-parity`, and hand-written `Packages/NMP` Swift wrappers. Deleted 2026-08-19 (`10794/transcript^38-39`, `d86af283`, `811b447f`, `fd839931`). Re-entered `fava2` on 2026-11-06 with decentralized per-crate `uniffi` features and object handles ([swift-bindings.md](../../../specs/swift-bindings.md#L15-L19), [L289-L338](../../../specs/swift-bindings.md#L289-L338)).
- **Plan 013 bugs:**
  1. **`bindgen_config` drops external `uniffi.toml` (`crates/fava-cli/src/swift.rs:180-200`):**
     ```rust
     // Current — skips every fava-* crate when an external app depends on fava2 via git/registry
     metadata.packages.iter().filter(|package| package.source.is_none())
     ```
     Drops all 6 `uniffi.toml` files (`fava`, `fava-blossom`, `fava-event-builder`, `fava-follows`, `fava-profile`, `fava-simple-groups`), breaking `omit_argument_labels = true` (`LiveSource` conformances) and `package_functions` (leaking `public func package*` doors guarded in-repo by `crates/fava-cli/swift_visibility_test.rs:21-80`). **Fix:** Scope to `native`'s resolved dependency graph, include any package whose manifest dir contains `uniffi.toml`, deduplicate normalized crate names, and unit-test a `git+https://...` `source`.
  2. **Non-atomic `remove_dir_all(out)` (`crates/fava-cli/src/swift.rs:42-68`):** Deletes `out` at line 43 before `generate()` (line 54) and `create_xcframework()` (line 60); any build failure wipes the previous working Swift package. **Fix:** Stage in a sibling temp dir (`tempfile::tempdir_in(out.parent())`) and swap on success.
- **Deferred limitation:** Multi-arch `lipo` grouping per Apple platform slice (`crates/fava-cli/src/swift.rs:255-277` vs `prepare.rs:786-813`) — unnecessary for Apple Silicon defaults; add only if Intel simulator or universal macOS targets are needed.
- **Rejected from `nmp-ffi`/`nmp-cli`:** Centralized `Ffi*` mirrors + `convert.rs` + Swift `Mirror` reflection tests (`fd839931`); 8-state `RowPullPhase` pull-ticket FSM (superseded by `Listening` drop guards + `withTaskCancellationHandler`); per-op OS thread isolation for blocking foreign callbacks ([boundaries.md](../../../specs/boundaries.md#L424-L428)); `.nmp.toml` / `features.toml` catalogs; `nmp-parity` ([swift-bindings.md](../../../specs/swift-bindings.md#L168-L170)).
- **Where `fava2` is better:** ~24× smaller (694 prod Rust LOC across `fava-uniffi` + `fava-uniffi-macros` + `fava-cli` + 58-LOC `Live.swift` vs 16,485+ LOC); decentralized third-party-extensible discovery from compiled `.a`; automatic Tokio entry via `#[fava_uniffi::export]`; `~30 ns` handle reads & `0.44 ms` p95 `FeedRows.apply`; `panic = "abort"` (`swift.rs:161`); Swift 6 strict concurrency over isolated `FavaGenerated`.

---

## 6. Phase 3 Corrections

| Draft Claim (`scratch/audits/nmp-historical.md`) | Correction Enforced Here ([verification.md](../verification.md)) |
|---|---|
| `:85` listed 9 workspace crates omitted from `docs/specs/boundaries.md:1416-1458` | Corrected to **10** omitted crates (added overlooked `fava-publications-store-memory`), plus unbuilt `fava-router-hints`. |
| `§4.2` proposed filtering `metadata.packages` by `uniffi.toml` presence alone | Added requirement to scope to `native`'s resolved dependency graph and deduplicate normalized crate names so duplicate registry versions cannot emit duplicate `[crate-roots]` keys. |
