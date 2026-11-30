# Decision: NIP-5D Napplets Support

- **Slug**: nip-5d-napplets
- **Decided**: 2026-11-30
- **Verdict**: go
- **Artifacts reviewed**: `problem.md`, `concept.md` (`intake.md` and `research.md` skipped; grounded against referenced primary research notes under `nostr-napplets/`, sibling `blossom-support/problem.md`, `.specify/memory/constitution.md`, `docs/specs/product.md`, and `docs/specs/boundaries.md`)

## Scorecard

| Criterion | Rating | Justification |
|-----------|--------|---------------|
| Problem validity | adequate | Real, immediate gap for `fava2`'s first napplet shell consumer (Opensidian) and future hosts to avoid hand-rolling NIP-5D protocol mechanics or adopting `nostr-sdk`, tempered by having one prospective consumer today and an unmerged draft ecosystem. |
| Evidence strength | adequate | `research.md` was skipped, but primary-source notes (`nostr-napplets/nip-5d-and-shells`, `opensidian-srcdoc-csp`, `opensidian-markdown-mount`, and the WebKitGTK 2.52.6 `webkitgtk-inline-navigation` probe) plus direct `fava2` repo inspection ground the NIP-5D manifest kinds (`5129`/`15129`/`35129`), tags (`x`/`R`/`O`/intents), host isolation path, and protocol-crate boundaries; kept at `adequate` because live published manifests were not tested and Opensidian's Rust-core integration, Rust `1.98.0` vs. `1.99.1` toolchain alignment, and Tauri IPC isolation remain unverified. |
| Value vs. inaction | adequate | Keeps Opensidian on `fava2` with a clean, reusable manifest boundary at small cost rather than pushing bespoke NIP-5D code or `nostr-sdk` into app code; tempered because inaction currently affects only one app and Option A leaves thin NAP brokering in the host for now. |
| Feasibility / appetite | strong | Option A is `small` (days) and composes cleanly onto existing `fava-subscriptions`, `fava-events`, `fava-live`, and `fava-nip19` primitives (matching `fava-follows`, `fava-profile`, and `fava-simple-groups`) without blocking on `blossom-support` (currently at `problem.md`), webview runtimes, or Swift bindings. |
| Strategic fit | strong | Fits `.specify/memory/constitution.md` and `docs/specs/boundaries.md`: keeps `fava` protocol-agnostic (One Owner per Concern), keeps Blossom in the separate `blossom-support` track, avoids Opensidian-specific coupling, starts with the smallest sound surface (Principle IV), and relies on clean breaks rather than speculative abstractions if the draft changes (Principle V). |
| Risk posture | adequate | Key risks — draft churn in `nostr-protocol/nips#2303`, Blossom coupling, over-validating shifting tags, and host webview blockers — are identified and bounded by Option A's read-only scope, `fava2`'s no-backwards-compatibility rule, separate `blossom-support` ownership, and the WebKitGTK 2.52.6 probe; residual risks stay around Opensidian's unconfirmed Rust-core bridge and toolchain gap (`1.98.0` vs. `1.99.1`), untested live manifests, and potential host-side NAP bridge duplication if a second shell arrives. |

## Verdict & Rationale

**Verdict: `go` (Option A — Read-only NIP-5D manifest resolution).**

Every criterion meets or exceeds the `go` threshold: problem validity, evidence strength, value vs. inaction, and risk posture are `adequate`, while feasibility/appetite and strategic fit are `strong`, and the owner explicitly selected Option A for now. Option A avoids betting heavily on an unmerged NIP draft (`nostr-protocol/nips#2303`) or blocking on `blossom-support`, while establishing a clean, general manifest-resolution boundary in `fava2` without leaking NIP-5D into `fava` or Opensidian concerns into `fava2`. Because `fava2` has no external consumers and favors clean breaks over defensive abstractions, a small read-only manifest layer is cheap to revise if the upstream draft shifts. The remaining unknowns — pinning the exact PR #2303 revision and real manifest fixtures, confirming the crate boundary/name with the owner, confirming Opensidian's Rust-core consumption and Rust `1.98.0`/`1.99.1` alignment, and naming the first published read-only applet milestone — belong in `$speckit-specify` rather than bouncing back to assessment.

## If go — Handoff to `$speckit-specify`

- **Problem**: `fava2` has no NIP-5D support today, forcing host applications (starting with Opensidian) to hand-roll NIP-5D manifest resolution or adopt `nostr-sdk` instead of staying on `fava2`.
- **Chosen approach**: **Option A — Read-only NIP-5D manifest resolution**. Resolve live NIP-5D manifest events (kinds `5129` pinned snapshots, `15129` replaceable roots, and `35129` publisher-scoped named applets) on top of existing `fava2` subscription and event primitives and decode their protocol meaning (`x` artifact SHA-256 hash, `R`/`O` required and optional capability domains, applet metadata, and advertised intents), while keeping `fava` unaware of NIP-5D.
- **In scope / out of scope**:
  - **In scope**: Host-side, read-only NIP-5D manifest event resolution and decoding in Rust for kinds `5129`, `15129`, and `35129`, keeping decoding permissive toward unknown or shifting draft tags per `fava2`'s minimal-validation rule.
  - **Out of scope**: Opensidian UI/editor/vault/approval-prompt concerns; webview/iframe sandbox, `srcdoc` CSP, WebKitGTK/Tauri IPC isolation; Opensidian-specific glue; adding NIP-5D awareness to `fava`; NIP-5A (`nsites`) and `eskema/nostrapps` (`napps`); Blossom artifact downloading, server discovery, and blob caching (owned separately by `blossom-support`); shell-side NAP capability brokering and cross-applet intent dispatch/lifecycle; manifest authoring and publishing; Swift/UniFFI bindings in this slice.
- **Success metrics**:
  - Opensidian consumes `fava2` for NIP-5D manifest resolution without adding `nostr-sdk` or hand-rolling NIP-5D manifest protocol code.
  - A concrete first-consumer end-to-end milestone resolves a real published read-only NIP-5D applet manifest (such as a feed or calendar) via `fava2` for execution in Opensidian.
  - A second, non-Opensidian host can use the same NIP-5D manifest support with zero Opensidian-specific concepts and zero NIP-5D awareness in `fava`.
- **Carried-forward open questions**:
  - Which exact `nostr-protocol/nips#2303` commit/revision and tag schema (metadata and intent tags alongside `d`, `x`, `R`, `O`) will the specification pin, and which real published manifests or `napplet/web` / `kehto/web` fixtures will serve as reference cases?
  - What is the approved crate boundary and name for NIP-5D manifest support (a new crate boundary requires owner sign-off)?
  - Which applet reference inputs should resolution accept (for example, `fava-nip19` event/address pointers, raw coordinates/IDs, or both)?
  - Confirm Opensidian will consume `fava2` from its Rust/Tauri core rather than a pure-JavaScript plugin, and confirm how the Rust toolchain gap (`fava2` `1.99.1` vs. Opensidian `1.98.0`) will be aligned before integration.
  - Name the concrete published read-only NIP-5D applet that defines the first-consumer acceptance check (note: Opensidian-side Tauri navigation/IPC isolation validation remains an Opensidian prerequisite outside `fava2`).
