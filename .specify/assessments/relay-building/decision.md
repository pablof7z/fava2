# Decision: Making fava capable of building relays

- **Slug**: relay-building
- **Decided**: 2026-12-03
- **Verdict**: go
- **Artifacts reviewed**: `intake.md`, `research.md`, `problem.md`, `concept.md`

## Scorecard

| Criterion | Rating | Justification |
|-----------|--------|---------------|
| Problem validity | strong | Repeated owner direction (`docs/EXPLICIT_REQUIREMENTS.md:90-92`, assumption A12), verified client-only gaps across shared crates, and immediate internal friction maintaining a patched external `nostr-rs-relay` Bazel graph and Python relay scripts. |
| Evidence strength | adequate | High-confidence evidence from current codebase inspection, internal history, and external relay-library prior art (Khatru, `rust-nostr`, Rnostr, Nostrify, `strfry`, `nostr-rs-relay`), plus explicit owner rulings on all scope boundaries; third-party external demand is unmeasured (expected since `fava2` currently has no external consumers). |
| Value vs. inaction | strong | Delivers Khatru-style programmable Rust relays over `fava2`'s shared event rules, retires the external patched `nostr-rs-relay` test/REPL setup, and aligns core primitive contracts alongside `specs/009` and `specs/010` instead of reworking them later. |
| Feasibility / appetite | adequate | Medium appetite (3–5 weeks) is credible: core crates (`fava-primitives`, `fava-event-model`, `fava-events`, `fava-observations`) already have zero client/network/publication dependencies, `tokio`/`tokio-tungstenite` are already in workspace dependencies, and keeping `fava-event-store` strictly a client cache bounds storage complexity. |
| Strategic fit | strong | Directly realizes `docs/specs/product.md`'s composable-primitives framing while adhering to `.specify/memory/constitution.md` (single owner per concern, smallest sound design, no added client boilerplate, and keeping deleted features out). |
| Risk posture | adequate | Main risks—scope creep into a public multi-tenant daemon, duplicating event rules between caller-supplied durable storage and `fava-events`, slow-peer stalls / unbounded `held` ID retention in `fava-observations`, and collisions with `specs/009`/`specs/010`—are explicitly bounded and mitigated by sequencing. |

## Verdict & Rationale

**Go** with **Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer**.

All six scorecard criteria rate `adequate` or `strong`, with every product-level scope and boundary question explicitly settled by the owner on 2026-12-03 (including approval of the new thin relay-serving crate boundary and keeping `fava-event-store` strictly a disposable client cache). Coordinating the core primitive cleanups with the queued `specs/009` and `specs/010` hardening work captures the architectural alignment once rather than twice, while immediate dogfooding as `fava2`'s local test/REPL relay provides a concrete, verifiable validation target from day one.

## If go — Handoff to `$speckit-specify`

- **Problem**: Rust developers building personal or custom programmable Nostr relays—and `fava2` itself for its local test and REPL relays—cannot compose a working relay from `fava2` today due to remaining client-only couplings (one-way wire framing and filter serialization, empty-relays verification bypass, opaque ingestion outcomes, client-oriented observation threading/memory) and the lack of a thin relay-serving layer.
- **Chosen approach**: **Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer** (Rust library only, coordinated with `specs/009` and `specs/010` for core primitive changes, then building a new thin relay-serving crate on top).
- **In scope / out of scope**:
  - *In scope*:
    - Core primitive relay-readiness across `fava-primitives`, `fava-events`, `fava-observations`, and `fava-relay` wire codecs (bidirectional NIP-01 message framing and filter deserialization, explicit signature verification without empty-relays trust bypass, structured ingestion outcomes for `OK`, and live-delivery behavior safe for long-lived peer subscriptions without stalling ingestion or unbounded `held` ID growth).
    - New thin Rust relay-serving crate covering incoming HTTP/WebSocket serving, NIP-01 (`EVENT`/`REQ`/`CLOSE`/`OK`/`EOSE`/`CLOSED`/`NOTICE`), NIP-11 HTTP relay info, server-side NIP-42 `AUTH` with per-connection read visibility, and caller-supplied write/read policy hooks plus caller-supplied durable storage integration.
    - Dogfooding the `fava2`-built relay in `fava2`'s test and REPL harness to retire the patched external `nostr-rs-relay` Bazel dependency.
    - Sequencing core primitive changes alongside `specs/009` and `specs/010` (`fava-events`, `fava-observations`, `fava-event-store`).
  - *Out of scope*:
    - Changing `fava-event-store` out of its strictly disposable client-cache role (relays bring or wrap their own durable store while reusing shared event, wire, and serving primitives).
    - Public multi-tenant internet relay operations (rate-limiting/DoS frameworks, IP/pubkey ban engines, clustering, operator config daemons, NIP-86 management API, NIP-77 negentropy sync).
    - Re-introducing deleted NIP-45 `COUNT` or NIP-50 full-text search.
    - Non-Rust surfaces (Swift/UniFFI bindings, `fava-repl` relay CLI commands) and Linux Bazel server platform triples (`MODULE.bazel`).
    - Any new boilerplate or server complexity on `fava` client callers.
- **Success metrics**:
  - A Rust developer can compose a working NIP-01 + NIP-11 + NIP-42 custom relay with custom write/read policies and a caller-supplied durable store without constructing client-only services or reimplementing core Nostr rules.
  - Behavioral correctness on untrusted peer verification, accurate `OK` outcomes, replacement/deletion/expiration rules, NIP-11 metadata, NIP-42 server `AUTH` and per-connection visibility, gap-free history + `EOSE` + live delivery, and slow-peer isolation.
  - `fava2` test and REPL harness runs on the `fava2`-built relay, retiring the patched external `nostr-rs-relay` Bazel dependency.
  - Zero regression across existing client crates, `fava-event-store` client-cache behavior, Swift/UniFFI projections, and all 33 per-crate BDD suites.
- **Carried-forward open questions**:
  - Exact crate name and public contract boundary for the new thin relay-serving crate and its caller-supplied durable storage trait.
  - How shared Nostr event rules (verification, replacement, NIP-09 deletion, NIP-40 expiration) and live fan-out compose with a caller-supplied durable relay store without duplicating rule logic or altering `fava-event-store`'s disposable-cache role.
  - Which fault-injection scripts in `fixtures/e2e-support/live/` (e.g., `post-handshake-close.py`) stay as specialized test fixtures versus moving to the `fava2`-built test relay.
  - Recording the owner's 2026-12-03 product rulings into `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/` (resolving assumption A12) as specification begins.
