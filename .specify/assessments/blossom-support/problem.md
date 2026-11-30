# Problem Definition: Blossom Support in Fava

- **Slug**: blossom-support
- **Created**: 2026-11-30
- **Inputs used**: user input + owner clarifications (`intake.md` and `research.md` skipped; grounded in existing repository docs and specs)

## Problem Statement

Nostr apps built on Fava (Rust apps and Swift/iOS apps) need to store, retrieve, list, and delete binary media alongside Nostr events, because relays only carry events and not binary blobs. Today Fava has no Blossom support at all — neither for managing a user's Blossom media server list (kind `10063`) nor for interacting with Blossom servers — forcing every consuming app to duplicate Blossom auth signing, server discovery, download fallback, and streaming media transfer logic outside Fava.

## Affected Users & Stakeholders

- **Users**:
  - **Rust Nostr app developers** using Fava crates (including `fava-repl` as DX harness) — must hand-roll or integrate separate Blossom libraries and wire them manually to Fava signing and event publication.
  - **Swift/iOS Nostr app developers** consuming Fava via UniFFI bindings (`examples/fava-showcase/`, `examples/fava-groups/`) — have no Fava-backed media workflow and must re-implement Blossom client logic natively in Swift.
  - **End users of Fava-based Nostr apps** — need portable, user-controlled media hosting across Blossom servers (uploading, viewing with resilience when a server is down, listing, deleting, and managing their preferred media servers) rather than host lock-in.
  - **Non-client / automation consumers** (bots, CLI tools, scripts) — `[NEEDS CLARIFICATION: confirm whether non-client/scripted consumers have any needs distinct from Rust/Swift apps]`.
- **Stakeholders**:
  - **Fava product owner / maintainer** — owns scope, crate boundaries (including approving any new protocol crate), and release priorities; previously identified Blossom as a required v1 capability and permanently excluded NIP-96 (`docs/notes/wanted-capabilities.md`, `docs/notes/roadmap.md`, `docs/notes/open-questions.md`).

## Goals

- Enable both Rust and Swift/iOS Fava consumers to handle core Blossom media operations — **kind `10063` media server list management plus blob upload, get, list, and delete** (BUD-01/02/03) — without duplicating Blossom protocol, authorization, or server-discovery boilerplate in every app.
- Support **uploading to one server** for now, while **automatically falling back across servers when a download fails** so media remains reachable if a server is unavailable.
- Support **streaming data as it arrives, progress callbacks, and cancellation** so consumers (especially mobile/iOS apps) can handle media cleanly without buffering everything blindly or blocking.
- Keep **blob caching owned by consuming apps** for now, avoiding premature local blob storage in Fava.
- Support a clean handoff between Blossom media and Nostr events while keeping construction, signing, and publishing separated and keeping `fava` core protocol-agnostic.
- Keep HTTP handling **internal to Blossom for now** (or reuse a sensible external HTTP crate across Blossom, NIP-11, etc., without inventing a new internal Fava HTTP abstraction crate prematurely).

## Non-Goals

- **NIP-96 media upload support** — permanently excluded by owner ruling (`docs/notes/wanted-capabilities.md:637`: "I don't want NIP-96 support ever (not planned, only blossom)").
- **Server-side Blossom hosting** — explicitly out of scope (client-side Blossom operations only).
- **UI or presentation components** — media pickers, image rendering, thumbnails, and progress widgets belong in consuming apps, not Fava (`docs/specs/boundaries.md:320-330`).
- **Blossom protocol coupling inside `fava` core** — `fava` knows no protocol (`docs/specs/boundaries.md:245-265`, `docs/specs/protocols.md:989-993`).
- **Multi-server fan-out uploads / automatic mirroring** — deferred for now (upload targets a single server).
- **Blob caching or offline blob storage in Fava** — deferred for now; apps own caching.
- **Extended Blossom BUDs** — deferred from initial scope: mirror (BUD-04), media optimization (BUD-05), upload preflight (BUD-06), payment-required (BUD-07), `imeta`/NIP-94 metadata generation (BUD-08), and blob reporting (BUD-09).

## Success Metrics

- **Zero consumer Blossom boilerplate (qualitative)**: Both Rust and Swift/iOS consumers can manage a user's kind `10063` server list and run upload, get (with automatic fallback), list, and delete — with streaming, progress callbacks, and cancellation — without writing custom kind `24242` auth-event signing or raw Blossom HTTP handling (baseline: zero Blossom support in Fava; 100% written by consumers).
- **Boundary cleanliness (measurable)**: `0` Blossom types, kinds, or HTTP dependencies added to `fava` core (baseline: `0` protocol dependencies in `fava` core).
- **End-to-end BUD-01/02/03 coverage (measurable)**: Core operations (kind `10063` read/update, single-server upload, download with server fallback, list, delete, streaming, progress, and cancellation) verified end-to-end in Rust and Swift (baseline: `0` operations implemented).

## Cost of Inaction

Every real Nostr application built on Fava that handles photos, profiles, articles, or chat attachments must either build its own Blossom client in Rust/Swift or bolt on an external Blossom stack disconnected from Fava's signer, event cache, and publication pipeline. That duplicates code across every consumer, breaks Fava's "no boilerplate on consumers" and "one way to do a thing" principles, and leaves an explicitly required v1 capability missing.

## Open Questions

- [NEEDS CLARIFICATION: Which server list(s) drive automatic download fallback — e.g., the blob author's kind `10063` list, the logged-in user's list, caller-supplied fallback servers, or a combination?]
- [NEEDS CLARIFICATION: Should `fava-repl` commands be part of the initial slice alongside Rust and Swift bindings?]
- [NEEDS CLARIFICATION: Do non-client/scripted consumers have any needs distinct from Rust/Swift interactive apps?]
