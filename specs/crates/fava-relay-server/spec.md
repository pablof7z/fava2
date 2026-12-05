# Feature Specification: `fava-relay-server`

**Feature Branch**: `017-relay-building`

**Created**: 2026-12-05

**Status**: Draft

**Input**: User-authored requirements for `fava-relay-server`, from Pablo's 2026-10-07 relay-building request and 2026-12-03 / 2026-12-05 rulings recorded in `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/relay-server.md`.

## Crate Responsibilities & Boundaries

`fava-relay-server` is a thin, Rust-only Nostr relay-serving crate composed directly over `fava-primitives`, `fava-event-model`, and `fava-event-store`.

- **Owns**:
  - Single-port HTTP/1.1 + WebSocket serving via `hyper` (`hyper-util`, `http`, `http-body-util`) and `tokio-tungstenite`, serving NIP-11 relay metadata (`RelayInfo`), CORS `OPTIONS` preflight, and RFC 6455 WebSocket upgrades on the same endpoint.
  - Per-connection NIP-01 session management (`EVENT`, `REQ`, `CLOSE`, malformed-frame `NOTICE`/`CLOSED` handling, subscription replacement, and graceful `RelayHandle::shutdown()` calling `EventCache::flush()`).
  - Gap-free backfill-to-live subscription handoff (`SubscriptionHub` over `fava-primitives::FilterIndex`) with zero post-`EOSE` event ID retention and non-blocking slow-peer isolation.
  - Khatru-style programmable policy hooks (`RelayPolicy`: `on_write`, `on_req`, `can_read_event`) with per-connection `ConnectionContext`.
  - Server-side NIP-42 `AUTH` (`AuthConfig`, per-connection unique challenges, kind `22242` verification, multi-pubkey connection context, and strict non-storage/non-broadcast of kind `22242`).
- **Does NOT own**:
  - Physical event storage, SQLite schemas, or LRU memory eviction (`fava-event-store`, `fava-event-store-sqlite`, `fava-event-store-memory`, or caller-supplied `StoreBackend`).
  - Nostr wire framing or filter indexing (`fava-primitives::wire`, `fava-primitives::FilterIndex`) or Nostr event lifecycle rules (`fava-event-model::rules`, `fava-event-store::resolve_deletions`).
  - Outbound client relay connections, REQ sharing, publishing queues, routing, or client facade assembly (`fava-relay`, `fava-relay-pools`, `fava-publications`, `fava-routing`, `fava-subscriptions`, `fava-observations`, `fava-events`, `fava`).
  - Multi-tenant public-relay operations (rate-limiting/DoS engines, IP/pubkey ban frameworks, clustering, operator daemons, NIP-86 management API, NIP-77 negentropy), NIP-45 `COUNT`, NIP-50 full-text search, Swift/UniFFI bindings, or the in-repo CLI wrapper (`fixtures/local-relay`).

### Chronological Rulings & Quote Provenance

All quotes below match `docs/EXPLICIT_REQUIREMENTS.md` and `docs/specs/relay-server.md`:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-10-07 | Codex session `01a1155f-577d-7473-b596-d29a6168223a` | `fava-new` | Requested making `fava2` capable of creating relays (Khatru-style and other relay frameworks) by aligning on composable primitives rather than a separate product coupled only to clients. |
| 2026-12-03 | Current session (`docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/product.md` A12) | `fava-new` | Selected Option B: thin Rust-only `fava-relay-server` composed directly over `fava2`'s shared primitives and `fava-event-store`, covering NIP-01, NIP-11, server-side NIP-42 `AUTH`, custom write/read policy hooks, and in-repo dogfooding replacing `nostr-rs-relay`. |
| 2026-12-03 | Current session (`docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/event-store.md` A56) | `fava-new` | Accepted fire-and-forget asynchronous writes (`OK true` means accepted) paired with `flush()` on shutdown; ruled to hard-delete replaced rows; ruled that storage reads return `Result`. |
| 2026-12-05 | Current session (`docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relay-server.md` A2) | `fava-new` | Rejected hand-rolling HTTP parsing; chose using a real HTTP server dependency (`hyper` + `hyper-util` + `http` + `http-body-util`). |
| 2026-12-05 | Current session (`docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/primitives.md` A24) | `fava-new` | Ruled not to reject unknown non-`#` wire filter keys (ignore them, matching `Event::Deserialize`), with supporting unknown/custom filter fields noted to revisit later. |

---

## User Scenarios & Testing *(mandatory)*

Every acceptance scenario below maps 1-to-1 to a passing Cucumber scenario in `crates/fava-relay-server/tests/features/*.feature`.

### User Story 1 - Assemble and run a NIP-01 relay over `fava-event-store` (Priority: P1)

A developer starts `RelayServer` directly over `fava-event-store` without any client-only services. Peers submit events, query stored history with limits and `limit: 0`, receive gap-free live arrivals across `EOSE`, replace or close subscriptions, observe standard replacement/deletion/expiration/ephemeral semantics, receive protocol errors for malformed frames or storage failures, and rely on `shutdown()` flushing queued background writes.

**Why this priority**: Core NIP-01 conformance over shared primitives and `fava-event-store` is the MVP that proves one unified architecture serves both clients and relays.

**Independent Test**: Run `crates/fava-relay-server/tests/features/nip01.feature` over loopback WebSocket against `RelayServer` instances backed by `MemoryStoreBackend::unbounded()`, gated/failing/delayed test backends.

**Acceptance Scenarios** (`crates/fava-relay-server/tests/features/nip01.feature`):

1. **Given** a running default relay with subscriber `bob` on kind `1`, **When** `alice` publishes a signed kind `1` note `"hello"` and later republishes it, **Then** the first publish returns `OK true ""` and delivers `"hello"` to `bob`, while the duplicate publish returns `OK true` with prefix `"duplicate:"` and sends no further event to `bob`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** a running default relay with subscriber `bob` on kind `1`, **When** `alice` submits an unsigned note, a bad-signature note, and a tampered-ID note, **Then** each receives `OK false` with prefix `"invalid:"`, `bob` receives nothing, and the store contains `0` events. *(Maps to `FR-001`, `FR-002`)*
3. **Given** a running default relay, **When** `alice` publishes replaceable kind `0` profiles `p1` (t=100), `p2` (t=200), republishes `p2`, publishes older `p0` (t=50), and publishes addressable kind `30023` articles `a1` (t=100) and `a2` (t=200) with `d="post"`, **Then** `p2` and `a2` hard-delete `p1` and `a1` (empty `ids` queries for `p1`/`a1`, `limit: 1` returns `p2`/`a2`), republishing `p2` returns `OK true "duplicate:"`, and older `p0` returns `OK false "invalid:"`. *(Maps to `FR-002`, `FR-003`)*
4. **Given** a running default relay holding `alice`'s note `note1` and profile `prof1`, **When** `mallory` submits a kind `5` deletion targeting `note1` and later `alice` submits kind `5` deletions targeting `note1` (`e` tag) and her kind `0` coordinate (`a` tag), **Then** `mallory`'s deletion does not delete `note1`, `alice`'s deletions hard-delete both targets so `ids` queries return empty, and republishing either target returns `OK false "blocked:"`. *(Maps to `FR-002`, `FR-003`)*
5. **Given** a relay seeded with an expired note at t=500 and live notes `live1` (t=300) and `live2` (t=200), **When** `alice` submits an already-expired note and `bob` queries kind `1` with `limit: 2`, **Then** the expired submission receives `OK false "invalid:"` and `bob` receives `live1,live2` (expired row excluded before `limit`). *(Maps to `FR-002`, `FR-003`)*
6. **Given** a running default relay with `bob` subscribed to kind `20001`, **When** `alice` publishes a signed kind `20001` ephemeral event `"ping"`, **Then** `alice` receives `OK true ""`, `bob` receives `"ping"` live, and the relay store contains `0` events. *(Maps to `FR-002`)*
7. **Given** a running default relay holding kind `1` notes `n1`, `n2`, `n3` and kind `7` reaction `r1`, **When** `bob` queries kind `1` with `limit: 2`, subscribes with `limit: 0`, opens a mixed subscription (`kind 1 limit 0` + `kind 7 limit 5`), replaces that subscription with kind `7` only, and closes it, **Then** history returns `n3,n2`, `limit: 0` returns empty history before `EOSE` then delivers live `n4`, mixed returns `r1` then delivers live `n5`, replacing stops kind `1` delivery, and `CLOSE` stops all delivery. *(Maps to `FR-004`)*
8. **Given** a relay with a gated read store holding `stored1`, **When** `bob` opens subscription `"gap"` while reads are gated, `alice` publishes `"live-during-backfill"`, and the gate releases, **Then** `bob` receives `"stored1"` before `EOSE` and `"live-during-backfill"` after `EOSE` with no duplicates. *(Maps to `FR-004`)*
9. **Given** a running default relay and connected peer `alice`, **When** `alice` sends invalid JSON, an unknown command, and a `REQ` with a malformed `#invalid` filter key, **Then** the first two receive `NOTICE`, the bad `REQ` receives `CLOSED` with prefix `"invalid:"`, and the connection remains alive to publish `"still-alive"`. *(Maps to `FR-004`)*
10. **Given** a relay backed by a failing store, **When** `alice` publishes an event and sends a `REQ`, **Then** the publish receives `OK false` with prefix `"error:"` and the `REQ` receives `CLOSED` with prefix `"error:"`. *(Maps to `FR-002`, `FR-004`)*
11. **Given** a relay backed by a delayed-write store, **When** `alice` publishes `"flushed-note"` (receiving `OK true ""`) and the relay shuts down gracefully, **Then** the physical backend holds `"flushed-note"` when `shutdown()` returns. *(Maps to `FR-003`)*

---

### User Story 2 - Apply custom write and read policies around shared mechanics (Priority: P1)

A relay builder supplies a `RelayPolicy` implementing `on_write`, `on_req`, and `can_read_event` to enforce custom admission and visibility rules while `fava-relay-server` handles framing, verification, storage, and live fan-out.

**Why this priority**: Khatru-style programmable policy around shared Nostr mechanics is the defining developer experience Pablo requested for custom relays.

**Independent Test**: Run `crates/fava-relay-server/tests/features/policies.feature` with custom `RelayPolicy` implementations.

**Acceptance Scenarios** (`crates/fava-relay-server/tests/features/policies.feature`):

1. **Given** a relay allowing writes only from `alice` and subscriber `watcher`, **When** `bob` publishes `"bob-note"` and `alice` publishes `"alice-note"`, **Then** `bob` receives `OK false "restricted: ..."` with nothing stored or broadcast, and `alice` receives `OK true ""` with `"alice-note"` delivered to `watcher`. *(Maps to `FR-005`)*
2. **Given** a relay rejecting kind `4` subscriptions with `"restricted: DMs disabled"`, **When** `alice` sends `REQ "dm-sub"` for kind `4`, **Then** `alice` receives `CLOSED` for `"dm-sub"` with prefix `"restricted:"`. *(Maps to `FR-005`)*
3. **Given** a relay hiding kind `1059` events from unauthenticated peers, **When** `alice` publishes public kind `1` and secret kind `1059` events both before and after `bob` subscribes to all kinds, **Then** `bob` receives only the kind `1` events in backfill and live delivery and never receives any kind `1059` event. *(Maps to `FR-005`)*

---

### User Story 3 - Authenticate connections with server-side NIP-42 `AUTH` (Priority: P2)

A relay configured with `AuthConfig` sends a unique challenge on each WebSocket connection, validates kind `22242` `AUTH` responses, isolates kind `22242` from storage and subscriptions, and exposes one or more authenticated pubkeys per connection to `RelayPolicy`.

**Why this priority**: Personal and private relays rely on NIP-42 `AUTH` to authorize writes and gate private reads per connection.

**Independent Test**: Run `crates/fava-relay-server/tests/features/nip42_auth.feature`.

**Acceptance Scenarios** (`crates/fava-relay-server/tests/features/nip42_auth.feature`):

1. **Given** a relay with NIP-42 `AUTH` enabled, **When** `alice` and `bob` connect, `bob` subscribes to all kinds, `alice` completes valid `AUTH`, and `alice` also submits a kind `22242` event via `EVENT`, **Then** `alice` and `bob` receive distinct challenges, `AUTH` returns `OK true ""`, `EVENT` kind `22242` returns `OK false "invalid:"`, `bob` receives nothing, and the store holds `0` events. *(Maps to `FR-006`)*
2. **Given** a relay with NIP-42 `AUTH` enabled and writes requiring auth, **When** `alice` submits `AUTH` events with wrong challenge, wrong relay URL, stale timestamp (1000 s old), wrong kind (`1`), and invalid signature, **Then** each receives `OK false "invalid:"` and a subsequent write still receives `OK false "auth-required:"`. *(Maps to `FR-006`)*
3. **Given** a relay with NIP-42 `AUTH` where writes require auth for `alice` and kind `1059` reads require auth as author, **When** `client` tries writing and subscribing unauthenticated, authenticates as `bob`, tries writing as `bob`, then authenticates as `alice` on the same connection and publishes/subscribes kind `1059`, **Then** unauthenticated actions get `"auth-required:"`, `bob`'s write gets `"restricted:"`, and after authenticating as `alice` both historical and live kind `1059` events are delivered. *(Maps to `FR-005`, `FR-006`)*

---

### User Story 4 - Serve NIP-11 relay metadata and CORS on the same port (Priority: P2)

A relay configured with `RelayInfo` serves NIP-11 JSON metadata and CORS headers over HTTP on the same TCP address and port that handles WebSocket upgrades, while prioritizing WebSocket `Upgrade` when both headers appear.

**Why this priority**: Nostr clients fetch NIP-11 metadata at the relay's endpoint before connecting or authenticating.

**Independent Test**: Run `crates/fava-relay-server/tests/features/nip11.feature`.

**Acceptance Scenarios** (`crates/fava-relay-server/tests/features/nip11.feature`):

1. **Given** a relay configured with NIP-11 name `"Personal Relay"` and NIP-42 `AUTH` enabled, **When** HTTP clients send `GET` with `Accept: application/nostr+json`, `OPTIONS`, plain `GET`, and a WebSocket upgrade also carrying `Accept: application/nostr+json`, **Then** NIP-11 `GET` returns `200` with `Content-Type: application/nostr+json`, `Access-Control-Allow-Origin: *`, name `"Personal Relay"`, and `supported_nips: [1, 9, 11, 40, 42]`, `OPTIONS` returns `204` with `Access-Control-Allow-Origin: *`, plain `GET` returns `426`, and the WebSocket upgrade succeeds and delivers an `AUTH` challenge. *(Maps to `FR-007`)*
2. **Given** a default relay with no `RelayInfo`, **When** an HTTP client sends `GET` with `Accept: application/nostr+json` and `alice` connects over WebSocket to publish `"ws-ok"`, **Then** the HTTP request receives `404` and the WebSocket publish receives `OK true ""`. *(Maps to `FR-007`)*

---

### User Story 5 - Isolate slow peers and bound long-lived subscription memory (Priority: P2)

A relay isolates stalled peers so they never block ingestion or healthy peers, and keeps long-lived subscription memory bounded across thousands of regular and ephemeral events.

**Why this priority**: Real relay sessions must survive unresponsive clients and long-running streams without stalls or unbounded ID retention.

**Independent Test**: Run `crates/fava-relay-server/tests/features/resource_safety.feature`.

**Acceptance Scenarios** (`crates/fava-relay-server/tests/features/resource_safety.feature`):

1. **Given** a relay with `peer_queue_capacity` 32, a stalled peer subscribed to kind `1` that stops reading, and a healthy peer subscribed to kind `1`, **When** `publisher` publishes `400` signed kind `1` events rapidly, **Then** the healthy peer receives all `400` events and the stalled peer is disconnected by the relay. *(Maps to `FR-008`)*
2. **Given** a running default relay with `watcher` subscribed to all kinds, **When** `publisher` streams `5,000` regular and `5,000` ephemeral events, **Then** `watcher` receives all `10,000` events and the relay store contains `5,000` events (bounded post-`EOSE` memory without storing ephemeral events). *(Maps to `FR-008`)*

---

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001 (Composable Rust-only serving layer over shared primitives)**: `fava-relay-server` MUST compose directly over `fava-primitives`, `fava-event-model`, and `fava-event-store` (`Arc<dyn EventCache>`) with zero client-only dependencies, zero `rusqlite` dependency, and zero `uniffi` projection.
  - Verbatim quote:
    > "let's start high level in terms of requirements of what fava should provide as public facing UX, the goal is not to create a completely separate product but rather for fava2 to align itself more with providing a robust set of primitives that are so composable that even a relay can be created without rearchitecting things explicitly to support that goal but rather to make fava less coupled with the intent of creating clients exclusively"
    *(2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-002 (NIP-01 `EVENT` verification, shared rules, and accurate `OK` outcomes)**: Incoming `EVENT` frames MUST be verified with `VerifyTrust::Untrusted`, evaluated through `fava-event-model::rules` and `fava-event-store::resolve_deletions`, skip persistence for ephemeral events, reject kind `22242`, and return accurate `OK` outcomes (`duplicate:`, `invalid:`, `blocked:`, `error:`, or policy reasons).
  - Provenance: 2026-12-03 Option B selection and read-`Result` ruling (`docs/specs/relay-server.md`).

- **FR-003 (Unified `fava-event-store`: hard-deleted replacements, pre-`LIMIT` expiry, fire-and-forget writes + shutdown `flush()`)**: Accepted writes MUST hard-delete replaced and deleted rows via `EventCache::write`, exclude expired rows before `LIMIT`, accept fire-and-forget async writes, and flush queued writes via `EventCache::flush()` on `RelayHandle::shutdown()`.
  - Verbatim quotes:
    > "the fire and forget is fine; it's a small cornerstore -- there are no guarantees in life. that's fine that the relay answers with OK true meaning I accepted this event... whether its persisted or not.. its fine if its not fully guaranteed. Yes, perhaps adding a flush() would be useful for shutdown though."
    > "let's just delete them -- we can revisit how to make the restoration of older versions work, but that's very much YAGNI compared to all this stuff youre pointing to"
    > "yeah, a reading error can return a result; sounds better for clients too, right?"
    *(2026-12-03, current session, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-004 (Gap-free `REQ`, `limit: 0`, replacement, `CLOSE`, and malformed-frame resilience)**: `REQ` MUST register live delivery before reading history, skip storage for `limit: 0` filters, apply `EventStore::DEFAULT_QUERY_LIMIT` when omitted, surface storage read errors via `CLOSED "error: ..."`, replace existing `sub_id`s atomically, release on `CLOSE`, and reply `NOTICE`/`CLOSED` on malformed frames without dropping the connection.
  - Verbatim quote on wire filters:
    > "4. I would prefer to not have to allow/reject any filter -- if there's no reason to have that validation of whether the filter received something known or not, then just dont validate it. If there's something beyond too-eager, validate-things-just-in-case, then I'm ok if for now we can't support unknwon filters. But we'd need to revisit that because supporting unknown filters would be good."
    *(2026-12-05, current session, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-005 (Programmable `RelayPolicy` hooks)**: `RelayPolicy` MUST support caller-supplied `on_write`, `on_req`, and `can_read_event` hooks receiving live `ConnectionContext` snapshots (including authenticated pubkeys).
  - Verbatim quote:
    > "I want fava2 to be possible to be used to also CREATE relays, similar to how khatru and other libraries -- perform some research and jot down notes into a $pad to we can $hash-out"
    *(2026-10-07, Codex session `01a1155f-577d-7473-b596-d29a6168223a`, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-006 (Server-side NIP-42 `AUTH` and kind `22242` isolation)**: When `AuthConfig` is enabled, each connection MUST receive a unique challenge, validate kind `22242` `AUTH` events (signature, kind, challenge tag, canonical relay URL, freshness window), track multiple authenticated pubkeys per connection, and never store or broadcast kind `22242` events.
  - Provenance: 2026-12-03 Option B selection (`docs/specs/relay-server.md`).

- **FR-007 (Same-port NIP-11 HTTP metadata and CORS via real HTTP server dependency)**: `fava-relay-server` MUST use `hyper` (`hyper-util`, `http`, `http-body-util`) alongside `tokio-tungstenite` to serve NIP-11 JSON (`200`/`404`), CORS headers (`OPTIONS` `204`), `426` fallback, and WebSocket upgrades on one port, prioritizing WebSocket `Upgrade` over NIP-11 `Accept`.
  - Verbatim quote:
    > "3. I would rather not hand roll http support; I would rather have a new depedency instead"
    *(2026-12-05, current session, `docs/EXPLICIT_REQUIREMENTS.md`)*

- **FR-008 (Slow-peer isolation and bounded post-`EOSE` subscription memory)**: Stalled peers MUST be disconnected via bounded per-peer outbound queues without blocking healthy peers, and post-`EOSE` live subscriptions MUST retain zero delivered event IDs across 10,000+ regular and ephemeral events.
  - Provenance: 2026-12-03 Option B design (`docs/specs/relay-server.md` A4, A5).

### Key Entities

- **`RelayServer` / `RelayServerBuilder` / `RelayHandle`**: Server configuration, listener binding (`bind` / `serve`), address/URL reporting, and graceful shutdown with `EventCache::flush()`.
- **`RelayPolicy` / `ConnectionContext` / `WriteDecision` / `ReadDecision`**: Caller-supplied write admission, `REQ` gating, and per-event read visibility hooks with connection metadata and authenticated pubkeys.
- **`AuthConfig`**: Optional server-side NIP-42 configuration (`relay_url`, `freshness_window`).
- **`RelayInfo`**: Optional NIP-11 relay metadata document with auto-finalized `supported_nips`.
- **`SubscriptionHub`** *(internal)*: Active connection/subscription registry over `fava_primitives::FilterIndex` managing `Backfilling` -> `Live` handoff and non-blocking slow-peer fan-out.

---

## Explicitly Excluded & Superseded

- **Multi-tenant public-relay operations**: Rate-limiting/DoS engines, IP/pubkey ban frameworks, clustering, config-driven operator daemons, NIP-86 management API, and NIP-77 negentropy sync are excluded from v1 (2026-12-03 Option B ruling).
- **Hand-rolled HTTP/1.1 parser (`httparse`)**: Explicitly rejected on 2026-12-05 ("I would rather not hand roll http support; I would rather have a new depedency instead").
- **Rejecting unknown non-`#` filter keys**: Explicitly rejected on 2026-12-05; unknown non-`#` keys are ignored in `FilterSnapshot::Deserialize` (with full unknown-filter support noted to revisit later).
- **Second relay-only storage trait (`RelayStore` / `MemoryRelayStore`)**: Rejected in favor of unifying on `fava-event-store`'s `EventCache`.
- **NIP-45 `COUNT` and NIP-50 full-text search**: Remain excluded across `fava2`.
- **Swift/UniFFI bindings, `fava-repl` relay CLI commands, and Linux Bazel server triples**: Excluded from v1 (2026-12-03 Option B ruling).

---

## Underdefined / Agent-Chosen Details *(Not in BDD)*

Covered by unit tests in `crates/fava-relay-server/src/` rather than BDD:

1. **Default constants**: `DEFAULT_PEER_QUEUE_CAPACITY = 256`, `DEFAULT_MAX_MESSAGE_SIZE = 512 KiB`, `DEFAULT_MAX_BACKFILL_STAGED = 256`, `DEFAULT_AUTH_FRESHNESS_WINDOW = 600 s`, and `GRACEFUL_WRITER_DRAIN_TIMEOUT = 2 s`.
2. **Backfill staging overflow cutoff**: Closing a backfilling subscription with `CLOSED "error: backfill staging limit exceeded"` when more than `256` live events arrive before storage backfill finishes (`hub::tests::backfill_staging_drains_and_overflow_closes_cleanly`).
3. **Challenge format**: 32-byte lowercase hex generated with `getrandom` (`auth::tests::generates_distinct_64_char_hex_challenges`).
4. **`RelayInfo::finalize` deduplication/sorting** (`info::tests::default_populates_standard_nips_and_finalize_adds_nip42`).

---

## Success Criteria *(mandatory)*

- **SC-001**: 100% of verified requirements (`FR-001` through `FR-008`) are covered by 21 passing, unskipped executable Cucumber BDD scenarios across `crates/fava-relay-server/tests/features/{nip01,policies,nip42_auth,nip11,resource_safety}.feature` (`fail_on_skipped()` enabled).
- **SC-002**: `fava-relay-server` has zero client-only dependencies, zero `rusqlite` dependency, and zero `uniffi` projection.
- **SC-003**: `crates/fava-relay-server/README.md`'s custom relay example compiles and executes cleanly via `cargo test --doc -p fava-relay-server` and `tools/bazelw test //crates/fava-relay-server:doc`.
- **SC-004**: `cargo test -p fava-relay-server` and `tools/bazelw test //crates/fava-relay-server:...` pass cleanly.
