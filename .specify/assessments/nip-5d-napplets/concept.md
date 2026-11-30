# Concept: NIP-5D Napplets Support

- **Slug**: nip-5d-napplets
- **Created**: 2026-11-30
- **Recommended option**: Option A — Read-only NIP-5D manifest resolution

## Options

### Option A — Read-only NIP-5D manifest resolution

- **Sketch**: Add focused, host-side NIP-5D manifest reading to `fava2` on top of existing subscription and event primitives. Given an applet reference or author and identifier, a host application resolves live NIP-5D manifest events (kinds `5129` pinned snapshots, `15129` replaceable roots, and `35129` publisher-scoped named applets) and reads their protocol meaning: the artifact SHA-256 hash (`x` tag), declared required and optional capability domains (`R` and `O` tags), applet metadata, and advertised intents. `fava` stays unaware of NIP-5D. Artifact downloading and SHA-256 verification stay out of NIP-5D so they compose cleanly with `fava2`'s separate `blossom-support` track once built (or a host-side fetch in the meantime), and the host owns its webview sandbox, approval prompts, and thin translation from granted read-only NAP requests to ordinary `fava` operations.
- **Appetite**: small (days; uncertain on draft-tag edge cases in `nostr-protocol/nips#2303`, and separately gated by Opensidian's Rust `1.98.0` vs. `fava2`'s `1.99` toolchain alignment)
- **Trade-offs**: Wins a clean, reusable protocol boundary immediately with minimal churn exposure while NIP-5D is an unmerged draft; keeps `fava` protocol-agnostic and keeps Blossom owned by the separate `blossom-support` assessment; gives Opensidian and any future host a shared way to resolve manifests on `fava2` without pulling in `nostr-sdk`. Sacrifices shared NAP capability brokering and manifest publishing for now, so each host writes its own thin bridge from guest requests to `fava` until real usage shows what belongs in `fava2`. Key risk: if NAP brokering turns out to be the heavier half of a real shell, a second consumer will duplicate that bridge until it is promoted later.
- **Rabbit holes**:
  - Pulling Blossom HTTP downloads, server discovery, or blob caching into NIP-5D instead of letting `blossom-support` own Blossom.
  - Over-validating draft manifest tags or hardcoding rules for alpha NAP capability domain names that are still shifting upstream.
  - Expanding scope to manifest authoring/publishing, NIP-5A (`nsites`), or `eskema/nostrapps` (`napps`).
  - Bending the manifest boundary around Opensidian's Markdown embed syntax, Tauri IPC, or plugin model.

### Option B — Full host-side NIP-5D consumption and NAP capability brokering

- **Sketch**: Provide a fuller host-side NIP-5D layer in `fava2` covering manifest resolution, verified HTML artifact loading (composed with `fava2`'s separate `blossom-support` capability to fetch and SHA-256-verify the blob against the manifest), and a transport-neutral NAP capability broker. The broker translates standard guest capability requests (such as relay subscriptions, event publishing, signing, and intent matching) into `fava2` operations while delegating permission policy, UI prompts, guest isolation, and local storage to the host application. A host wires its iframe sandbox and message port, supplies policy decisions, and hands protocol work to `fava2`.
- **Appetite**: medium (weeks; high uncertainty because verified artifact loading depends on `blossom-support` landing first, the target NAP capability subset is undecided, and cross-shell conformance against alpha tooling such as Kehto and Paja is untested)
- **Trade-offs**: Wins near-zero NIP-5D and NAP boilerplate for Opensidian and any second shell, delivering one shared implementation of both manifest handling and Nostr capability brokering. Sacrifices schedule independence and stability: it commits substantial surface to an unmerged NIP draft and alpha NAP registry, blocks on `blossom-support`, and risks leaking host lifecycle or permission-UX assumptions into `fava2`. Key risk: upstream protocol churn or host-runtime mismatches force heavy rework before a single real applet runs smoothly.
- **Rabbit holes**:
  - Coupling NIP-5D to Blossom before `blossom-support` settles its own scope, or building a temporary Blossom downloader that creates two paths for blobs.
  - Implementing broad NAP domains (signing, guest storage, cross-applet intent routing and lifecycle) before proving a single read-only applet end-to-end.
  - Absorbing webview `MessagePort` handshakes, CSP rules, or user-approval state machines into `fava2` because NIP-5D's web binding mixes transport and capability rules.
  - Chasing conformance with alpha reference shells before cross-shell compatibility exists in the ecosystem.

### Option C — Defer NIP-5D in `fava2` (prototype on generic primitives in the host first)

- **Sketch**: Add no dedicated NIP-5D support to `fava2` yet. Let Opensidian prove a first working napplet shell using `fava2`'s existing generic event subscriptions, signing, and publishing — paired with `fava2`'s separately assessed Blossom support once ready — while keeping minimal NIP-5D manifest parsing and read-only NAP bridging inside Opensidian as an experiment. Introduce dedicated NIP-5D support in `fava2` only after a real published applet runs end-to-end, host-side sandboxing is proved, and NIP-5D stabilizes or a second `fava2` shell needs it.
- **Appetite**: small (zero scope in `fava2` now; days of exploratory work shifted to Opensidian)
- **Trade-offs**: Wins zero churn in `fava2` from an unmerged draft and alpha registry, avoids committing to protocol boundaries before Opensidian settles Rust-core vs. JS-plugin integration and WebKitGTK `srcdoc` CSP, and lets `blossom-support` (an explicitly required v1 capability with broader app demand) proceed cleanly first. Sacrifices `problem.md`'s first success metric in the near term: Opensidian must hand-roll NIP-5D manifest handling in app code, increasing the risk that it reaches for `nostr-sdk` or a JS Nostr library instead of staying on `fava2`.
- **Rabbit holes**:
  - Prototype NIP-5D code in Opensidian hardening into permanent bespoke Nostr logic or drifting onto a competing Nostr stack.
  - Leaving the shared prerequisites (Rust toolchain mismatch `1.99` vs. `1.98.0` and Blossom support) unresolved, which blocks Opensidian even on generic `fava2` usage.

## Recommendation

Recommend **Option A — Read-only NIP-5D manifest resolution**, provided the decision gate confirms Opensidian will consume `fava2` from Rust and names a concrete first read-only applet milestone; otherwise defer under **Option C**.

Option A matches `problem.md`'s goals and success metrics at a `small` appetite without betting heavily on an unmerged specification (`nostr-protocol/nips#2303`) and an alpha NAP registry. It establishes a clean boundary right away: `fava2` owns NIP-5D manifest event resolution and decoding, `fava` stays protocol-agnostic, Blossom blob retrieval stays cleanly in the separate `blossom-support` track, and Opensidian owns its UI, sandbox, CSP, and policy. That keeps Opensidian on `fava2` rather than hand-rolling NIP-5D manifest logic or adopting `nostr-sdk`, while proving portability because manifest resolution carries zero Opensidian-specific concepts. Because `fava2` maintains no backwards compatibility, a small manifest layer is cheap to revise if the draft shifts — whereas Option B carries high churn risk and blocks on `blossom-support` before a single applet has even been run in a real shell.

If Opensidian instead chooses a pure-JavaScript plugin path that cannot link Rust `fava2`, or wants to validate Linux WebKitGTK `srcdoc` CSP before touching `fava2`, `$speckit-assess-decide` should select **Option C (defer)** rather than building Option A speculatively.

## Out of Scope (for the recommended option)

- Opensidian UI and editor concerns: workspace tabs, Markdown embed syntax, Reading/Live Preview/Source rendering, user approval prompts (such as "Load calendar"), and vault reads or writes.
- Host-side webview and sandbox runtime concerns: iframe isolation, `srcdoc` Content Security Policy inheritance, Linux WebKitGTK verification, and Tauri IPC or native-command isolation.
- Opensidian-specific plugins, Tauri wrappers, or host-app glue inside `fava2`.
- Adding NIP-5D awareness or protocol coupling to `fava`.
- Adjacent specifications: NIP-5A static websites (`nsites`) and `eskema/nostrapps` (`napps`).
- Blossom artifact downloading, server discovery, and blob caching inside NIP-5D (tracked separately in `blossom-support`; hosts fetch and SHA-256-verify artifacts directly or compose with `fava2`'s Blossom support once available).
- Shell-side NAP capability brokering (relay, signing, and storage request translation) and cross-applet intent dispatch or lifecycle management.
- Authoring and publishing NIP-5D applet manifests.
- Swift/UniFFI bindings for NIP-5D in the initial slice.

## Assumptions to Validate

- Opensidian will host its Nostr integration in Rust/Tauri core (exposing what the frontend needs) rather than in a pure-JavaScript plugin that cannot directly use `fava2`.
- The Rust toolchain gap between `fava2` (`1.99`) and Opensidian (`1.98.0`) can be resolved so Opensidian can depend on `fava2`.
- A specific NIP-5D draft revision (`nostr-protocol/nips#2303`) and a concrete first-consumer acceptance scenario (resolving and running a real published read-only applet such as a feed or calendar) are chosen before specification begins.
- Host-side read-only consumption is sufficient for the initial milestone; manifest authoring and publishing can remain deferred.
- Artifact retrieval and SHA-256 verification will compose with `fava2`'s separate `blossom-support` work once ready (or stay in the host temporarily) rather than adding Blossom logic into NIP-5D.
- Leaving thin read-only NAP brokering in Opensidian initially does not push Opensidian toward `nostr-sdk` or create excessive protocol duplication before a second shell exists.
- Opensidian's isolated host-document approach for `srcdoc` CSP works on target platforms including Linux WebKitGTK; if host sandboxing is blocked, `fava2` NIP-5D work should defer.
- Rust-only support is sufficient for the initial milestone, with Swift/UniFFI bindings deferred until a native mobile host needs NIP-5D.
