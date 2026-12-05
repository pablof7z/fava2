# Feature Specification: Composable Relay Building

**Feature Branch**: `017-relay-building`

**Created**: 2026-12-03

**Status**: Implemented

**Input**: Assessment handoff from `.specify/assessments/relay-building/decision.md` (Option B — Composable Primitives + Thin Khatru-Style Relay Serving Layer), reconciled with the owner's 2026-12-03 architectural rulings (unify on `fava-event-store` directly, hard-delete replaced versions, surface `Result` on storage reads and one-shot queries, and delete unnecessary machinery) and 2026-12-05 rulings (ignore unknown non-`#` filter keys rather than rejecting them; use a real HTTP server dependency rather than hand-rolling HTTP parsing).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Assemble and Run a Custom NIP-01 Relay from Composable Primitives (Priority: P1)

A developer builds a personal or custom Nostr relay by composing `fava2`'s shared event, protocol-framing, storage (`fava-event-store` with SQLite, in-memory, or a custom storage backend), and live-delivery primitives with a thin relay-serving layer—without setting up client-only services (`fava-publications`, `fava-routing`, `fava-relay-pools`, or client accounts). Nostr clients connect over WebSocket, submit events and receive accurate `OK` outcomes, query stored history up to the requested limit followed by `EOSE` and gap-free live arrivals, replace or close subscriptions cleanly, and observe standard Nostr replacement, deletion, expiration, and ephemeral-event rules.

**Why this priority**: This is the core MVP that proves `fava2`'s existing storage and event primitives plus a thin serving layer compose into a working Nostr relay with one shared architecture rather than a parallel relay stack.

**Independent Test**: Start a relay assembled from `fava2`'s shared primitives, `fava-event-store` (SQLite or unbounded memory backend), and the thin serving layer; connect standard Nostr clients to publish regular, replaceable, addressable, ephemeral, expired, and NIP-09 deletion events, query history with limits and `limit: 0`, observe live arrivals across `EOSE`, replace and close subscriptions, flush on shutdown, and verify every protocol reply and stored outcome.

**Acceptance Scenarios**:

1. **Given** a running relay assembled over `fava-event-store` without client-only services (`fava-publications`, `fava-routing`, `fava-relay-pools`), **When** a connected peer submits a valid signed regular event, **Then** the relay verifies the event ID and signature, accepts it into storage, replies with `OK` `true`, and delivers the event to all matching live subscriptions.
2. **Given** a relay holding stored events, **When** a peer sends a `REQ` with one or more filters (each optionally specifying a `limit`, defaulting to `500` when omitted), **Then** the relay returns matching non-expired historical events ordered newest-first (breaking equal timestamps by lowest event ID within the result set) up to each filter's limit, sends `EOSE`, and then streams subsequent matching arrivals without missing events that arrived during history loading.
3. **Given** a peer with an active subscription, **When** the peer sends another `REQ` using the same subscription ID, **Then** the relay replaces the prior subscription's filters, sends history and `EOSE` for the new filters, and stops delivering events matching only the replaced filters; **When** the peer sends `CLOSE`, **Then** delivery stops and subscription resources are released.
4. **Given** a peer submitting an ephemeral event (kinds `20000`–`29999`), **When** the event passes verification and policy, **Then** the relay does not persist it to storage, delivers it to matching active subscriptions, and acknowledges it with `OK` `true`.
5. **Given** a peer submitting a newer replaceable/addressable event or a valid same-author NIP-09 deletion event, **When** accepted, **Then** superseded or deleted rows are physically removed from storage so subsequent queries (including `ids` queries and `limit` queries) never return or waste limit slots on them, and re-submitting an already-deleted event is rejected with a clear `OK` `false` reason.

---

### User Story 2 - Apply Custom Write and Read Policies Around Shared Mechanics (Priority: P1)

A developer building a personal, community, or domain-specific relay supplies their own application policy—such as restricting which authors or event kinds may publish, gating subscription requests, or filtering individual events from both historical queries and live streams—while relying entirely on `fava2` for Nostr framing, verification, replacement/deletion/expiration rules, storage, and subscription lifecycle management.

**Why this priority**: Programmable policy around shared Nostr mechanics is the defining user experience of Khatru-style relay building; without it, developers cannot build custom personal relays.

**Independent Test**: Attach custom write-admission and read-visibility policies to a running relay (for example, allowing only specific authors to write and hiding restricted kinds from unauthorized peers) and verify that rejected writes return `OK` `false` with the policy reason, rejected subscriptions return `CLOSED` with the policy reason, and filtered events never appear in either stored backfill or live delivery.

**Acceptance Scenarios**:

1. **Given** a relay configured with a custom write policy that rejects an incoming valid event with a machine-readable reason (such as `blocked:` or `restricted:`), **When** a peer submits that event, **Then** the relay does not store or broadcast the event and responds with `OK` `false` carrying that reason.
2. **Given** a relay configured with a read-request policy that rejects a `REQ` with a reason (such as `auth-required:` or `restricted:`), **When** a peer sends that `REQ`, **Then** the relay does not open a subscription and responds with `CLOSED` carrying that reason.
3. **Given** a relay configured with a per-event read-visibility policy, **When** a peer queries stored history or receives live events, **Then** events disallowed by the policy for that connection are omitted from both initial history and live delivery.

---

### User Story 3 - Authenticate Connections with Server-Side NIP-42 AUTH and Per-Connection Visibility (Priority: P2)

A relay operator requires or supports client authentication so peers can prove control of one or more Nostr public keys on a live connection. The relay issues a unique challenge per connection, validates incoming NIP-42 authentication events, records authenticated identities on the connection without storing or broadcasting the authentication event, and exposes those authenticated identities to write and read policies.

**Why this priority**: Personal and private relays routinely require NIP-42 authentication to authorize writes and protect private events (such as gift wraps or private groups).

**Independent Test**: Connect a Nostr client to an auth-enabled relay, verify challenge delivery on connection, confirm that unauthenticated gated writes/reads receive `auth-required:`, complete NIP-42 authentication with a valid kind `22242` event, confirm the event is neither stored nor broadcast to other subscribers, and verify that gated writes and private reads now succeed for that authenticated identity.

**Acceptance Scenarios**:

1. **Given** a relay with NIP-42 authentication enabled, **When** a peer connects, **Then** the relay sends an `AUTH` challenge unique to that connection.
2. **Given** a peer responding with a valid signed kind `22242` event matching the connection's challenge, relay URL, and freshness window, **When** the relay processes the `AUTH` message, **Then** it responds with `OK` `true`, associates the event's public key with that connection, and never stores or broadcasts the kind `22242` event to any subscriber.
3. **Given** a peer responding with an `AUTH` event that has a mismatched challenge, wrong relay URL, expired or far-future timestamp, wrong kind, or invalid signature, **When** the relay processes it, **Then** it rejects the authentication with `OK` `false` carrying an explanatory reason and does not associate that public key with the connection.
4. **Given** a connection that has authenticated as one or more public keys, **When** the peer submits events or opens subscriptions, **Then** write and read policies receive the connection's current set of authenticated public keys and distinguish unauthenticated (`auth-required:`) from authenticated-but-unauthorized (`restricted:`) outcomes.

---

### User Story 4 - Serve NIP-11 Relay Metadata on the Same Endpoint (Priority: P2)

A relay operator configures relay metadata (such as name, description, pubkey, contact, supported NIPs, and limitations) so Nostr clients and directories can inspect the relay's capabilities over HTTP at the same address clients use for WebSocket connections.

**Why this priority**: Nostr clients routinely fetch NIP-11 relay documents before connecting or authenticating; serving NIP-11 on the same endpoint is part of standard relay behavior.

**Independent Test**: Issue an HTTP request with `Accept: application/nostr+json` to a running relay's endpoint and verify the configured JSON metadata and CORS headers are returned; issue a WebSocket upgrade request to the exact same endpoint and verify a normal relay session starts.

**Acceptance Scenarios**:

1. **Given** a running relay configured with NIP-11 metadata, **When** an HTTP client requests the relay endpoint with `Accept: application/nostr+json`, **Then** the relay responds with HTTP `200`, `Content-Type: application/nostr+json`, CORS allowance header (`Access-Control-Allow-Origin: *`), and the configured JSON metadata document.
2. **Given** the same running relay endpoint, **When** a Nostr client initiates a WebSocket upgrade request, **Then** the relay establishes a WebSocket Nostr session on the same address and port.

---

### User Story 5 - Dogfood as `fava2`'s Local Test and REPL Relay While Simplifying Client Storage (Priority: P2)

`fava2` maintainers run the repository's local E2E test suite and interactive REPL against a thin local relay binary built directly on `fava-relay-server` and `fava-event-store-sqlite`, retiring the patched external `nostr-rs-relay` build dependency. Clients simultaneously benefit from cleaner storage behavior: replaced and expired events no longer waste query `limit` slots, read errors surface cleanly on one-shot queries instead of returning misleading empty results, and cancelling an unconfirmed local replaceable edit in the same session still restores the prior confirmed version without keeping historical replaced rows in the database.

**Why this priority**: Dogfooding validates the public relay-building UX against `fava2`'s own client stack under real protocol flows while removing external build-graph burden and deleting unnecessary storage-version machinery.

**Independent Test**: Run `fava2`'s client E2E tests and interactive REPL relay helper using the `fava2`-built local relay with the patched external `nostr-rs-relay` dependency removed, and confirm all client E2E tests and all existing per-crate BDD suites pass.

**Acceptance Scenarios**:

1. **Given** `fava2`'s local E2E test suite and REPL relay helper switched to the `fava2`-built local relay over `fava-event-store-sqlite`, **When** tests and REPL sessions execute publish, subscribe, replace, delete, expiration, and NIP-42 authentication flows, **Then** all flows succeed identically without requiring `nostr-rs-relay`.
2. **Given** a client app that edits a replaceable event (creating unconfirmed V2 over confirmed V1) and cancels V2 in the same session before any relay accepts it, **Then** V1 is restored immediately in the UI without keeping replaced versions in storage; once any relay accepts V2, the in-memory V1 backup is dropped immediately.
3. **Given** existing `fava2` client applications and Swift/UniFFI bindings, **When** they build and run after the shared primitive updates, **Then** live subscriptions stay infallible and resilient to cache hiccups, one-shot local queries surface storage read errors instead of silent empty results, and all client test suites pass.

---

### Edge Cases

- **Untrusted peer events with no upstream relay provenance**: Peer-submitted events arrive without an upstream relay URL; they MUST always undergo full event ID and signature verification and MUST never trigger client-local trust bypasses.
- **Malformed client frames**: Invalid JSON, unknown message types, missing required fields, malformed filters, or oversized/invalid hex identifiers return a protocol error (`NOTICE`, `OK` `false`, or `CLOSED` as appropriate) without crashing the connection or affecting other peers.
- **Storage read failures**: If storage fails during a relay `REQ` backfill or admission lookup, the relay returns `CLOSED` with an `error:` reason (or `OK` `false` with `error:`) rather than pretending the store is empty. On clients, one-shot local queries surface the read error while live subscriptions degrade gracefully to empty backfill so online relay streaming keeps working.
- **Fire-and-forget writes & clean shutdown**: Relay `EVENT` writes may complete asynchronously through `fava-event-store`'s background writer after acceptance (`OK true` means the relay accepted the event); graceful relay shutdown MUST flush queued writes to disk before exiting.
- **Duplicate, superseded, deleted, and expired submissions**:
  - Duplicate already-stored events return `OK` `true` with a `duplicate:` message (and are not re-broadcast unnecessarily).
  - Older replaceable/addressable events superseded by a newer stored version are not stored and return an accurate `OK` `false` outcome without displacing the newer version.
  - Events matching an existing deletion record or already past their NIP-40 expiration timestamp are rejected with accurate `OK` `false` reasons and are not stored or broadcast.
- **Slow or unresponsive peers**: A peer that stops reading its WebSocket stream MUST NOT stall event ingestion, storage writes, or live delivery to other connected peers; slow peers are isolated via bounded per-peer buffering and disconnected cleanly when full.
- **Unbounded memory on long-lived subscriptions**: A subscription that stays open across tens of thousands of regular or ephemeral events MUST NOT retain every delivered event ID indefinitely in memory.
- **Concurrent arrival during history load**: An event accepted while a new `REQ` is reading stored history MUST be delivered to that subscription without being lost in the gap between historical query and live registration, and without sending duplicate copies of the same event during that handoff.
- **`REQ` with `limit: 0`**: Any filter with `limit: 0` skips stored history; when all filters in a `REQ` have `limit: 0`, the relay returns zero historical events, sends `EOSE` immediately, and delivers subsequent matching live events.
- **Expired and replaced rows in limited queries**: Replaced versions are hard-deleted on replacement and expired rows are excluded inside storage before applying `limit`, so neither wastes `limit` slots for clients or relays.
- **Unconfirmed edit cancelled after app restart**: If a client creates an unconfirmed replaceable draft, restarts the app while still offline, and cancels the draft after restart, the in-memory V1 backup is absent; cancelling deletes the draft and clears the coordinate so the next relay fetch restores V1 cleanly.
- **NIP-42 event isolation**: A kind `22242` authentication event submitted inside `EVENT` or `AUTH` MUST never be persisted to storage and MUST never be forwarded to any subscription, even one with an unfiltered `REQ`.

## Requirements *(mandatory)*

### Functional Requirements

#### Shared Composable Primitives

- **FR-001**: The shared protocol layer MUST support bidirectional NIP-01 message framing, including decoding client-to-relay messages (`EVENT`, `REQ`, `CLOSE`, `AUTH`), decoding wire filters (ignoring unknown non-`#` keys rather than rejecting them, matching `Event` deserialization), and encoding relay-to-client messages (`EVENT`, `EOSE`, `CLOSED`, `OK`, `NOTICE`, `AUTH`).
- **FR-002**: The shared event-ingestion primitives MUST enforce full event ID and signature verification on any untrusted event regardless of whether upstream relay provenance is present, while preserving unsigned/local client draft workflows only when explicitly opted in by client callers.
- **FR-003**: The shared event-rule layer MUST expose structured admission outcomes distinguishing stored, duplicate, ephemeral, superseded, invalid (bad ID or signature), deleted, expired, policy-rejected, and storage-error results so relays produce accurate protocol `OK` acknowledgments.
- **FR-004**: Shared Nostr event rules—verification, filter matching, replaceable/addressable winner selection (newest `created_at`, lowest event ID tie-break), NIP-09 deletion (`e` and `a` tags by matching author, normalized per `specs/010`), and NIP-40 expiration—MUST have a single authoritative implementation reused across clients and relays without duplicating rule logic.
- **FR-005**: The shared live-delivery indexing primitive MUST support gap-free registration before historical backfill and MUST allow long-lived relay subscriptions without blocking ingestion on slow consumers and without unbounded memory growth from retaining delivered event IDs (including ephemeral events).
- **FR-006**: `fava-event-store` (with `fava-event-store-sqlite`, `fava-event-store-memory`, or caller-supplied storage backends) MUST serve as the single shared storage primitive for both clients and relays:
  - Replaced versions of replaceable/addressable events MUST be physically hard-deleted on replacement (and superseded older arrivals MUST NOT be stored), removing the need to retain historical versions or scan all versions.
  - Expired events MUST be excluded inside storage backends before applying query `limit`.
  - Storage read operations and one-shot local queries MUST surface read errors (`Result`) instead of silently returning empty results, while live client subscriptions MUST remain infallible and degrade gracefully to empty backfill on cache read error.
  - Storage MUST support flushing queued background writes for graceful shutdown, and the in-memory backend MUST support an unbounded mode (no silent LRU eviction) for in-memory relays and tests.
  - Client cancellation (`stop()`) of an unconfirmed local replaceable edit MUST still restore the prior confirmed version within the same session via lightweight in-memory tracking in `fava-events`, dropping that backup as soon as any relay confirms the edit.
- **FR-007**: Shared primitives used by relays MUST remain usable without constructing client-only services (`fava-publications`, `fava-routing`, `fava-relay-pools`, or client signers/accounts), and existing `fava` client callers MUST require no server dependencies or server boilerplate.

#### Thin Relay-Serving Layer

- **FR-008**: The relay-serving layer MUST accept incoming WebSocket connections and manage per-connection Nostr sessions, including multiple concurrent subscriptions per connection, subscription replacement when a `REQ` reuses an active subscription ID, and subscription teardown on `CLOSE` or disconnect.
- **FR-009**: On receiving a client `EVENT`, the relay-serving layer MUST run verification, caller write policy, and shared Nostr event rules (replacement, deletion, expiration, ephemeral handling), write non-ephemeral accepted events to the shared `fava-event-store` instance, deliver accepted events to matching live subscriptions, and send an `OK` message with standard machine-readable reason prefixes (`duplicate:`, `invalid:`, `blocked:`, `auth-required:`, `restricted:`, `error:`).
- **FR-010**: On receiving a client `REQ`, the relay-serving layer MUST validate the filters, evaluate caller read-request policy (returning `CLOSED` on rejection), register live delivery before reading stored history, query the shared store for filters without `limit: 0` (defaulting omitted per-filter limits to `500`, returning `CLOSED` with `error:` on storage read failure, or sending zero historical events when all filters have `limit: 0`), apply per-event read-visibility filtering, send newest-first visible historical matches, send `EOSE`, and then forward matching visible live arrivals.
- **FR-011**: The relay-serving layer MUST support caller-supplied write-admission policies, read-request policies, and per-event read-visibility policies, passing connection context including any authenticated public keys.
- **FR-012**: The relay-serving layer MUST accept any `fava-event-store` instance (SQLite, in-memory, or custom backend) without coupling to a single database engine or inventing a second storage trait.
- **FR-013**: The relay-serving layer MUST serve caller-configured NIP-11 relay metadata in response to HTTP requests with `Accept: application/nostr+json` (including `Content-Type: application/nostr+json` and `Access-Control-Allow-Origin: *`) on the same endpoint that handles WebSocket upgrades, backed by a real HTTP server dependency rather than hand-rolled HTTP parsing.
- **FR-014**: The relay-serving layer MUST support server-side NIP-42 authentication: issuing a unique challenge per connection, validating incoming `AUTH` events (valid signature, kind `22242`, matching `challenge` tag, matching `relay` tag URL, and timestamp within the configured freshness window), replying with `OK`, tracking one or more authenticated public keys per connection, and preventing kind `22242` events from ever being stored or broadcast.
- **FR-015**: The relay-serving layer MUST isolate slow or unresponsive peers so one stalled connection cannot block event ingestion, storage, or delivery to other connected peers, and MUST support graceful shutdown that flushes queued storage writes before returning.
- **FR-016**: The relay-serving layer MUST reject or report malformed client protocol frames cleanly without terminating the relay or disrupting other connections.

#### In-Repo Dogfooding & Governance

- **FR-017**: The repository MUST provide a minimal local relay binary built from `fava-relay-server` and `fava-event-store-sqlite` that runs `fava2`'s E2E test suite and interactive REPL relay helper, enabling complete removal of the patched external `nostr-rs-relay` build dependency and `@protobuf`.
- **FR-018**: Core primitive changes MUST be coordinated with queued core hardening work (`specs/009` and `specs/010`) so `fava-events`, `fava-observations`, and `fava-event-store` stay consistent and avoid rework.
- **FR-019**: Product specifications and the explicit requirements ledger (`docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/`) MUST be updated before or alongside implementation to record the owner's 2026-12-03 and 2026-12-05 relay-building, storage, filter-decoding, and HTTP-dependency rulings and resolve open assumptions A12 (`docs/specs/product.md`, `docs/specs/boundaries.md`) and A14 (`docs/specs/fava.md`).

### Key Entities *(include if feature involves data)*

- **Relay Session / Connection**: Represents one connected Nostr peer; owns its active subscription table, bounded outbound message buffer for slow-peer isolation, optional NIP-42 authentication challenge, and set of authenticated public keys.
- **Relay Subscription**: A peer's named interest (`sub_id` + set of Nostr filters) on a connection; transitions cleanly from registered-for-live + historical backfill -> `EOSE` -> live arrival streaming -> replaced or closed.
- **Shared Event Store (`fava-event-store`)**: Single storage primitive shared by clients and relays (backed by SQLite, in-memory, or a custom backend); hard-deletes replaced and deleted rows, excludes expired events before `limit`, surfaces read errors cleanly, and supports `flush()` on shutdown.
- **Admission Outcome**: Structured result of evaluating an incoming event through verification, policy, and Nostr lifecycle rules; carries the exact accept/reject status and machine-readable reason needed to form `OK`.
- **Relay Policies (Write, Read-Request, Read-Visibility)**: Caller-supplied rules evaluated with connection context (including authenticated identities) to allow/reject event writes, allow/reject `REQ` subscriptions, or filter individual events from historical and live delivery.
- **Relay Metadata Document (NIP-11)**: Caller-configured descriptive metadata served to HTTP metadata requests on the relay endpoint.
- **Authentication Challenge & Identity (NIP-42)**: Per-connection challenge string issued by the relay and the verified public key(s) subsequently bound to that connection upon valid kind `22242` proof.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A developer can assemble and start a working personal/custom relay (supporting NIP-01, NIP-11, server NIP-42 `AUTH`, custom write/read policies, and `fava-event-store` with SQLite or memory storage) without constructing any client-only services (`fava-publications`, `fava-routing`, `fava-relay-pools`), without duplicating storage traits or SQLite schemas, and without writing custom Nostr wire parsing, signature verification, or replacement/deletion/expiration logic.
- **SC-002**: 100% of protocol conformance scenarios pass against a `fava2`-built relay: untrusted peer signature verification, accurate `OK` outcomes (including `duplicate:`, `invalid:`, `blocked:`, `auth-required:`, `restricted:`, `error:`), hard-deleted replaceable/addressable superseding, NIP-09 deletion, backend-filtered NIP-40 expiration, ephemeral non-persistence, gap-free history + `EOSE` + live delivery (including `limit: 0`), subscription replacement/`CLOSE`, NIP-11 HTTP metadata, NIP-42 authentication with kind `22242` non-storage/non-broadcast, and clean shutdown flush.
- **SC-003**: Under a slow/stalled peer test (one connected peer stopping reads while events are published continuously), healthy connected peers continue receiving live matching events with no ingestion stall, and memory usage for long-lived subscriptions receiving 10,000+ regular and ephemeral events remains bounded rather than growing proportionally to total delivered events.
- **SC-004**: 100% of `fava2`'s existing local E2E client tests and REPL relay workflows pass against the `fava2`-built local relay, and the patched external `nostr-rs-relay` and `@protobuf` dependencies are completely removed from the build graph.
- **SC-005**: 100% of existing client crate tests and all per-crate BDD suites pass with zero Swift/UniFFI breakage, zero server boilerplate for client callers, same-session V1 restore on `stop_publication` intact without retaining replaced rows in storage, and read errors surfaced cleanly on one-shot queries.

## Assumptions

- **Target relay class (owner ruling, 2026-12-03)**: v1 targets personal and custom programmable relays (Khatru-style) plus in-repo dogfooding for `fava2`'s test and REPL harness. Public multi-tenant internet relay operations (rate-limiting/DoS frameworks, IP/pubkey ban engines, clustering, config-driven operator daemons, NIP-86 management API, NIP-77 negentropy sync) are out of scope for v1.
- **Unified storage & fire-and-forget writes (owner ruling, 2026-12-03)**: Clients and relays share `fava-event-store` (`fava-event-store-sqlite`, `fava-event-store-memory`, or custom `StoreBackend`). Fire-and-forget asynchronous writes are accepted for personal/custom relays (`OK true` means the relay accepted the event), paired with `flush()` for clean shutdown. Replaced versions are hard-deleted on replacement (reversing the earlier retention of replaced rows for `ids` queries and removing `EventCache::versions`), with lightweight in-memory V1 rollback inside `fava-events` for same-session publication cancellation.
- **Read errors (owner ruling, 2026-12-03)**: Storage read methods and one-shot local queries return `Result` (superseding the earlier Oct 14 empty-`Vec` ruling for one-shot queries), while live client subscriptions remain infallible and degrade gracefully to empty backfill on cache read error so online streaming and SwiftUI bindings stay simple.
- **Simplicity-first query edge cases**: Because replaced rows are hard-deleted and expired rows are filtered inside storage before `limit`, ordinary limited queries return full pages without extra pagination machinery. If a per-connection `can_read_event` policy hides some rows from a limited query, returning fewer than `limit` (or narrowing filters in `on_req`) is accepted rather than adding SQLite cursor-pagination machinery; equal-timestamp tie-breaking inside SQLite stays aligned with `specs/010`'s index layout without duplicating `id` into every secondary index.
- **Excluded protocol features & filter under-validation (owner rulings, 2026-12-03 & 2026-12-05)**: Previously deleted NIP-45 `COUNT` and NIP-50 full-text search remain out of scope. Per the owner's 2026-12-05 ruling, `FilterSnapshot` deserialization does NOT reject unknown non-`#` filter keys (such as `"search"` or custom extension fields); it ignores them, matching `Event` deserialization. Supporting unknown/custom filter fields in `FilterSnapshot` is noted to revisit later.
- **Real HTTP server dependency (owner ruling, 2026-12-05)**: `fava-relay-server` uses a real HTTP server dependency (`hyper` + `hyper-util` + `http` + `http-body-util` alongside `tokio-tungstenite`) rather than hand-rolling HTTP/1.1 parsing or custom stream wrappers.
- **Platform & language surface (owner ruling, 2026-12-03)**: v1 is Rust library only. Swift/UniFFI bindings, `fava-repl` relay CLI commands, and Linux server Bazel platform triples (`MODULE.bazel`) are out of scope for v1.
- **Sequencing (owner ruling, 2026-12-03)**: Core primitive changes in `fava-events`, `fava-observations`, and `fava-event-store` are coordinated with queued hardening plans `specs/009-fava-reactivity-and-facade-hygiene` and `specs/010-event-store-indexes-and-consistency`, with `fava-relay-server` built on top.
- **Standard NIP defaults**:
  - NIP-42 authentication timestamp freshness window defaults to ±10 minutes (configurable by the relay builder).
  - NIP-11 HTTP responses include `Access-Control-Allow-Origin: *` per NIP-11 guidance.
  - Replaceable (`0`, `3`, `10000`–`19999`), addressable (`30000`–`39999`), ephemeral (`20000`–`29999`), NIP-09 deletion (`5`), NIP-40 `expiration` tag, and NIP-42 `AUTH` (`22242`) follow published NIP definitions.
- **Fault-injection test scripts**: Standard local relay testing and REPL runs migrate to the `fava2`-built local relay (retiring `nostr-rs-relay`), while specialized wire-level fault-injection fixtures (such as `run-post-handshake-close.py`, `run-failure-endpoint.py`, `run-scripted-relay.py`, `run-publication-relay.py`, `run-auth-relay.py`) remain separate.
- **No external consumers**: Per repository rules, breaking internal crate interfaces cleanly (updating all in-repo callers in the same change) is preferred over compatibility shims.
