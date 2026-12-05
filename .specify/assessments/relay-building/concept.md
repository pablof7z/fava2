# Concept: Making fava capable of building relays

- **Slug**: relay-building
- **Created**: 2026-12-03
- **Recommended option**: Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer *(selected by owner on 2026-12-03)*

## Options

### Option A — Relay-Ready Core Primitives Only
- **Sketch**: Remove the remaining client-only assumptions from `fava2`'s existing core crates (`fava-primitives`, `fava-events`, `fava-observations`, and `fava-relay` wire framing) so a developer can compose a custom relay using their own network listener and peer-session loop without fighting client assumptions. `fava2` does not add a listening server, connection manager, or policy framework.
- **Appetite**: small to medium (roughly 1–2 weeks; aligned with `specs/009` and `specs/010`).
- **Trade-offs**:
  - *Wins*: Zero new crate boundaries or HTTP/WebSocket server dependencies; keeps maintenance surface minimal.
  - *Sacrifices*: Does not deliver a Khatru-like "import and run a custom relay" developer experience and does not replace `fava2`'s external `nostr-rs-relay` test/REPL stack without extra harness work.
  - *Risks*: Without an end-to-end serving consumer, primitive ergonomics remain unvalidated against real relay traffic.
- **Rabbit holes**: Over-generalizing `fava-observations` or `fava-event-store` to anticipate hypothetical serving architectures without a real consumer.

### Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer *(Selected)*
- **Sketch**: Remove the remaining client-only couplings in shared primitives (two-way NIP-01 wire framing and filter decoding, explicit verification and structured admission outcomes, and live-delivery behavior safe for long-lived peer subscriptions) — coordinated with `specs/009` and `specs/010` — and add a thin, owner-approved Rust relay-serving crate on top. The serving layer handles incoming HTTP/WebSocket connections, NIP-11 relay metadata, per-connection `REQ`/`CLOSE`/`EOSE`/live forwarding with slow-peer isolation, `EVENT` -> `OK` handling, server-side NIP-42 `AUTH` with per-connection read visibility, and caller-supplied write/read policy hooks. `fava-event-store` remains strictly a disposable client cache: relays supply or wrap their own durable storage while reusing `fava2`'s shared event rules, wire framing, and serving mechanics. Validated end-to-end by dogfooding as `fava2`'s local test/REPL relay (replacing the external patched `nostr-rs-relay` dependency).
- **Appetite**: medium (roughly 3–5 weeks across coordinated primitive updates, the thin serving crate, and test/REPL dogfooding).
- **Trade-offs**:
  - *Wins*: Delivers the Khatru-style Rust developer experience anchored on personal/custom relays and immediate in-repo dogfooding; preserves `fava-event-store`'s clean client-cache semantics without muddying client code; isolates untrusted-peer session concerns inside the serving crate rather than leaking them into client primitives; lets `fava2` retire its patched external `nostr-rs-relay` Bazel graph.
  - *Sacrifices*: Adds a new crate boundary and HTTP/WebSocket server dependencies; requires careful design of the boundary between caller-supplied durable relay storage and `fava2`'s shared event-rule/live-fanout primitives so rules are not duplicated.
  - *Risks*: If durable relay storage sits outside `fava-event-store`, replacement/deletion/expiration rules and history-before-live handoff must still have one owner and stay consistent without duplicating logic.
- **Rabbit holes**: Drifting from a personal/custom relay library into a public multi-tenant relay daemon (config files, IP/pubkey rate limiters, abuse/DoS engines, clustering, metrics, NIP-86 management API, NIP-77 negentropy sync); re-introducing deleted NIP-45 `COUNT` or NIP-50 search; adding Swift/UniFFI bindings or Linux Bazel triples before needed.

### Option C — Defer Until Core Hardening and a Concrete Relay Consumer Exist
- **Sketch**: Take no relay-building work now; finish `specs/005`–`specs/013` first and revisit relay building later.
- **Appetite**: small (no new implementation budget now).
- **Trade-offs**:
  - *Wins*: Zero added scope during queued client hardening.
  - *Sacrifices*: Leaves assumption A12 open, keeps the external patched `nostr-rs-relay` Bazel graph, and risks `specs/009`/`specs/010` landing without aligning primitive boundaries for relay composability.
  - *Risks*: Rework on `fava-events` and `fava-observations` shortly after `specs/009`/`specs/010` land.
- **Rabbit holes**: Informally stretching `specs/009`/`specs/010` to anticipate unapproved relay needs.

## Recommendation

**Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer**, selected by the owner on 2026-12-03 with explicit scope bounds:
- **Target class**: Personal / custom programmable relays (Khatru-style) plus in-repo dogfooding for `fava2` tests and REPL (replacing `nostr-rs-relay`).
- **Storage boundary**: `fava-event-store` stays strictly a disposable client cache; relays bring or wrap their own durable store while reusing shared event, wire, and serving primitives.
- **Protocol scope (v1)**: NIP-01 (`EVENT`/`REQ`/`CLOSE`/`OK`/`EOSE`/`CLOSED`/`NOTICE`), NIP-11 HTTP info, server-side NIP-42 `AUTH` with per-connection read visibility, and caller-supplied write/read policy hooks.
- **Surface**: Rust library only.
- **Sequencing**: Coordinate core primitive changes with `specs/009` and `specs/010` (`fava-events`, `fava-observations`, `fava-event-store`), then build the serving crate on top.

## Out of Scope (for the recommended option)

- Public multi-tenant internet relay operations (DoS/abuse mitigation frameworks, rate-limiting engines, clustering, operator config daemons, NIP-86 management API, NIP-77 negentropy sync).
- Turning `fava-event-store` into a durable relay database (it stays a disposable client cache).
- NIP-45 `COUNT` and NIP-50 full-text search (previously removed from `fava2`).
- Swift/UniFFI bindings, `fava-repl` relay CLI commands, and Linux Bazel server platform triples (`MODULE.bazel`).
- Any added boilerplate or server complexity on `fava` client callers.

## Assumptions to Validate

- Shared Nostr event rules (verification, filter matching, replacement, NIP-09 deletion, NIP-40 expiration) and live fan-out can compose cleanly with a caller-supplied durable relay store without duplicating rule logic or changing `fava-event-store`'s disposable-cache semantics.
- Coordinating core primitive changes with `specs/009` and `specs/010` yields cleaner boundaries and avoids double rework on `fava-events` and `fava-observations`.
- Existing workspace crates (`tokio`, `tokio-tungstenite`) plus a minimal HTTP upgrade/NIP-11 serving mechanism suffice without pulling in a heavyweight web framework.
- Replacing `nostr-rs-relay` in `fava2`'s test/REPL harness is practical with a lightweight in-process/local durable store implementation for tests while keeping fault-injection scripts (such as abrupt post-handshake close) separate if needed.
