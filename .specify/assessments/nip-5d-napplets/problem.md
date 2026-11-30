# Problem Definition: NIP-5D Napplets Support

- **Slug**: nip-5d-napplets
- **Created**: 2026-11-30
- **Inputs used**: user input only (intake.md and research.md skipped; grounded in user-referenced transcript 01a21ca8-c311-7f71-ab5b-1b93d4fff7a9/transcript and repository product/boundary docs)

## Problem Statement

Developers building applications on `fava2` that want to act as NIP-5D napplet shells — starting with Opensidian as the first consumer — have no NIP-5D support in `fava2` today, even though `fava2` already provides lower-level Nostr building blocks. As a result, when an application wants to resolve, verify, and host portable Nostr applets (such as a calendar or feed in a workspace tab or embedded inside a Markdown note), it must either reimplement NIP-5D protocol mechanics by hand or adopt a competing Nostr stack; this matters now because Opensidian is actively evaluating napplet integration and needs a clear boundary between what `fava2` owns and what stays in the host application.

## Affected Users & Stakeholders

- **Users**: Application developers building on `fava2` (first consumer: Opensidian) — must currently hand-roll NIP-5D protocol handling or adopt an external Nostr library (`nostr-sdk`) instead of staying on `fava2`.
- **Users**: End users of `fava2`-based applications (such as Opensidian users) — want to run focused, interactive Nostr applets (for example, a read-only Nostr feed in a workspace tab or an interactive calendar embedded inside a Markdown note) safely isolated from private keys and local application data such as their vault.
- **Users**: Napplet authors and publishers — [NEEDS CLARIFICATION: whether authoring and publishing NIP-5D applet manifests through `fava2` is part of the problem to solve now, or whether only host-side consumption is in scope].
- **Stakeholders**: Pablo Fernández — owner and decision-maker for both `fava2` and `opensidian`, setting product scope, architectural boundaries, and priority.
- **Stakeholders**: Future `fava2`-based applications — depend on `fava2` keeping its architecture general and free of single-app coupling rather than bending to Opensidian's host environment.

## Goals

- Enable `fava2`-based applications to support NIP-5D napplets without each consumer reimplementing NIP-5D protocol mechanics in application code, proved first by Opensidian.
- Establish a clean, general responsibility boundary between what `fava2` owns for NIP-5D and what any host application owns for its UI, local storage, and sandbox runtime.
- Allow Opensidian to stay on `fava2` for its NIP-5D needs rather than splitting across a competing Nostr library (`nostr-sdk`) or ad-hoc protocol code.
- Keep `fava` unaware of NIP-5D and keep `fava2` free of Opensidian-specific assumptions, upholding `fava2`'s standing rule of serving all applications rather than a single consumer.

## Non-Goals

- Opensidian UI and editor concerns: workspace tabs, Markdown syntax for embeds, Reading/Live Preview/Source rendering, user approval prompts (such as "Load calendar"), and vault reads or writes.
- Host-side webview and sandbox runtime concerns: iframe isolation, `srcdoc` Content Security Policy inheritance, Linux WebKitGTK verification, and Tauri IPC or native-command isolation.
- Shipping Opensidian-specific plugins, Tauri wrappers, or host-app glue inside `fava2`.
- Supporting adjacent but distinct specifications: NIP-5A static websites (`nsites`) and `eskema/nostrapps` (`napps`).
- [NEEDS CLARIFICATION: Boundary non-goals inside `fava2` remain unsettled — specifically whether Blossom artifact fetching and SHA-256 verification, shell-side NAP capability brokering, intent routing, and manifest publishing belong in `fava2` or stay outside.]

## Success Metrics

- Opensidian adopts `fava2` for its NIP-5D needs without adding a competing Nostr library (`nostr-sdk`) or hand-rolling NIP-5D protocol mechanics in application code (baseline: `fava2` has zero NIP-5D support and Opensidian has no napplet integration).
- [NEEDS CLARIFICATION: Concrete first-consumer end-to-end applet milestone — for example, resolving and running a real published read-only NIP-5D applet such as a feed or calendar in Opensidian] (baseline: no published NIP-5D applet has been resolved or run via `fava2` in Opensidian).
- Qualitative portability check: a second, non-Opensidian application can adopt the same NIP-5D support without inheriting Opensidian-specific concepts or rewriting protocol boilerplate (baseline: not yet applicable — no NIP-5D support exists in `fava2`).

## Cost of Inaction

If `fava2` does not support NIP-5D, Opensidian must either write and maintain bespoke NIP-5D protocol code inside the app or adopt a competing Rust Nostr stack (`nostr-sdk` plus ad-hoc NIP-5D and Blossom handling), and every future `fava2`-based shell will duplicate the same boilerplate — undercutting `fava2`'s purpose of keeping protocol complexity out of applications.

At the same time, NIP-5D is an unmerged draft specification (`nostr-protocol/nips#2303`) with an alpha ecosystem and untested cross-shell compatibility, so investing before scope boundaries and the target draft stabilize carries churn risk that the decision stage should weigh against deferring.

## Open Questions

- [NEEDS CLARIFICATION: What responsibilities belong inside `fava2` for NIP-5D — manifest handling only, or also Blossom artifact fetching and SHA-256 verification (Blossom is currently absent from `fava2`), shell-side NAP capability brokering (relay access, signing, storage), and intent routing across manifests?]
- [NEEDS CLARIFICATION: Is initial support limited to consuming and hosting napplets in a shell, or must it also cover authoring and publishing NIP-5D applet manifests?]
- [NEEDS CLARIFICATION: Which NIP-5D draft revision and initial subset of NAP capability domains are targeted (for example, read-only relay access first versus signing, storage, and intents), given that NIP-5D is an unmerged draft and the NAP registry is alpha?]
- [NEEDS CLARIFICATION: How will Opensidian integrate the Nostr side — in Opensidian's Rust/Tauri core or through a JavaScript plugin — since a JS plugin cannot directly link Rust crates unless core exposes them?]
- [NEEDS CLARIFICATION: Which target platforms and bindings are required for the initial milestone — Rust only (for Opensidian's backend) or also Swift/UniFFI bindings?]
- [NEEDS CLARIFICATION: How should the Rust toolchain gap between `fava2` (declares Rust `1.99`) and Opensidian (pins Rust `1.98.0`) be resolved so Opensidian can consume `fava2`?]
- [NEEDS CLARIFICATION: What concrete end-to-end acceptance scenario defines success for the first consumer (for example, opening a specific published read-only applet in an Opensidian tab or inline Markdown note)?]
