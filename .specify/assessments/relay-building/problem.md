# Problem Definition: Making fava capable of building relays

- **Slug**: relay-building
- **Created**: 2026-12-03
- **Inputs used**: `intake.md`, `research.md`, owner answers (2026-12-03)

## Problem Statement

Developers who want to build personal or custom programmable Nostr relays in Rust—as well as `fava2` itself for its local test and REPL relays—cannot compose a working relay from `fava2` today because remaining core behaviors and protocol surfaces assume a client role (outbound-only wire and transport handling, client-trusted verification bypass, opaque ingestion outcomes, client-oriented observation memory/threading, and no thin relay-serving layer). As a result, `fava2` falls short of its goal of being a general library of composable Nostr primitives rather than a client-exclusive SDK, forcing relay builders and `fava2`'s own test harness onto external relay binaries (`nostr-rs-relay`) and hand-rolled protocol scripts.

## Affected Users & Stakeholders

- **Users**:
  - **Rust developers building personal or custom programmable Nostr relays (Khatru-style)** — cannot assemble a custom relay from `fava2` without rewriting bidirectional wire framing, explicit verification and `OK` reporting, server transport/session handling, server NIP-42 `AUTH`, and pluggable policy hooks.
  - **`fava2` maintainers and test/REPL authors** — currently maintain a patched external `nostr-rs-relay` Bazel build graph and ad-hoc Python relay scripts (`fixtures/e2e-support/live/`, `examples/fava-repl/with-relay.sh`) because `fava2` cannot serve as a local relay itself.
  - **`fava2` client-application developers (Rust and Swift/UniFFI)** — indirectly affected because changes to shared primitives (`fava-primitives`, `fava-events`, `fava-observations`, `fava-relay`) must preserve client simplicity, performance, and `fava-event-store`'s disposable-cache semantics.
- **Stakeholders**:
  - **Product owner (Pablo)** — confirmed Option B (composable primitives + new thin relay-serving crate boundary), Rust-only scope, `fava-event-store` remaining strictly a disposable client cache, and sequencing coordinated with `specs/009` and `specs/010`.
  - **Queued core-hardening streams (`specs/009` & `specs/010`)** — operate on the same core crates (`fava-events`, `fava-observations`, `fava-event-store`) and will be coordinated with the core primitive changes.

## Goals

- Enable Rust developers to build personal or custom programmable Nostr relays (Khatru-style) by composing `fava2`'s shared primitives with a thin relay-serving layer, without creating a separate parallel product or duplicating Nostr event rules.
- Eliminate remaining client-only couplings in shared primitives (bidirectional wire framing and filter decoding, explicit verification and structured admission outcomes, and live-delivery behavior safe for long-lived peer subscriptions).
- Provide a thin relay-serving layer covering NIP-01 (`EVENT`/`REQ`/`CLOSE`/`OK`/`EOSE`/`CLOSED`/`NOTICE`), NIP-11 HTTP metadata, server-side NIP-42 `AUTH` with per-connection read visibility, and caller-supplied write/read policy hooks.
- Keep `fava-event-store` strictly a disposable client cache; let relay builders supply or wrap their own durable storage while reusing `fava2`'s shared event, wire, and serving primitives.
- Dogfood the relay-building capability inside `fava2` to replace the external patched `nostr-rs-relay` test/REPL setup.
- Preserve single-owner crate clarity and client ergonomics so client apps pay no extra boilerplate or server-complexity cost.

## Non-Goals

- Building a separate relay product disconnected from `fava2`'s shared primitives.
- Shipping a turnkey, config-file-driven standalone relay daemon or targeting public multi-tenant internet relays (DoS/rate-limiting/clustering/operator daemons) in v1.
- Changing `fava-event-store` away from its disposable client-cache semantics.
- Re-introducing previously removed features (NIP-45 `COUNT`, NIP-50 full-text search).
- Non-Rust surfaces (Swift/UniFFI bindings, `fava-repl` relay CLI commands) and Linux Bazel server platform triples in v1.
- Adding server machinery or boilerplate to the client-app experience.

## Success Metrics

- **Khatru-style custom relay composition (qualitative, verifiable)**: A Rust developer can assemble a working NIP-01 + NIP-11 + NIP-42 relay with custom write/read policies and a caller-supplied durable store using `fava2`'s shared primitives and thin serving crate, without constructing client-only services (`fava-publications`, `fava-routing`, `fava-relay-pools`) or rewriting Nostr verification, filtering, replacement, deletion, or wire framing. (baseline: not possible today)
- **NIP-01 / NIP-11 / NIP-42 behavioral correctness (measurable)**: A relay built on `fava2` verifies untrusted peer events, reports accurate `OK` outcomes, enforces replacement/deletion/expiration rules, serves NIP-11 metadata over HTTP, supports server-side NIP-42 `AUTH` and per-connection read visibility, delivers limited initial history + `EOSE` + live arrivals without gaps, and isolates slow peers from stalling ingestion. (baseline: not supported today)
- **In-repo dogfooding (measurable)**: `fava2`'s test and REPL harness runs on a `fava2`-built relay, allowing removal of the patched external `nostr-rs-relay` Bazel dependency (and reducing/replacing ad-hoc Python relay scripts where covered). (baseline: 1 patched external `nostr-rs-relay` binary + 4 live relay helper scripts in `fixtures/e2e-support/live/`)
- **Zero client regression (measurable)**: Existing client crates, `fava-event-store` client-cache behavior, Swift/UniFFI projections, and all 33 per-crate BDD suites remain green with no new boilerplate on `fava` client callers. (baseline: 33 per-crate BDD suites on `master`)

## Cost of Inaction

If nothing is built, `fava2` remains functional for client apps and local event workflows, but leaves its broadened product direction (assumption A12 in `docs/specs/product.md`) unrealized. Developers wanting a programmable Rust relay must use external ecosystems (`rust-nostr`'s `nostr-relay-builder`, Khatru, `nostr-rs-relay`) without sharing code with `fava2`, `fava2` keeps maintaining its external patched `nostr-rs-relay` Bazel build graph and Python relay scripts, and queued work in `specs/009` and `specs/010` risks landing without aligning core primitive contracts for relay composability.

## Open Questions

All assessment-stage scope questions were resolved by the owner on 2026-12-03. Remaining design-level details (to settle during specification) are:

- [NEEDS CLARIFICATION: Exact crate name and public contract boundary for the new thin relay-serving crate and its caller-supplied storage trait.]
- [NEEDS CLARIFICATION: Exact boundary between `fava-events` / `fava-observations` and a relay's durable storage so replacement, NIP-09 deletion, NIP-40 expiration, and live fan-out stay single-owner without forcing `fava-event-store` out of its disposable-cache role.]
- [NEEDS CLARIFICATION: Which specific scripts in `fixtures/e2e-support/live/` (fault-injection scripts like `post-handshake-close.py` vs. standard local relay) should be replaced vs. kept as fault-injection fixtures.]
