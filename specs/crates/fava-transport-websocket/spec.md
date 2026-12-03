# Feature Specification: `fava-transport-websocket`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-transport-websocket`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, `docs/specs/relays.md`, `docs/specs/blossom.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-transport-websocket` is the production `fava_relay::Transport` implementation: it opens real WebSocket connections for `fava-relay`, encodes and decodes NIP-01 text frames on the wire, provides zero-overhead runtime raw traffic callbacks (`on_traffic`), and fetches relay NIP-11 documents over plain HTTP(S).

- **Owns**:
  - Opening WebSocket connections (`ws://` / `wss://`, including loopback `127.0.0.1`) via `WebSocketTransport::connect` with a `20 s` dial deadline (`CONNECT_DEADLINE`) and returning a `fava_relay::TransportSession`.
  - Default-on WebSocket liveness monitoring (`30 s` idle `Ping`, `10 s` `Pong`/inbound-activity timeout bounding the `Ping` write itself, control frames excluded from `on_traffic`, deadlock-free terminal teardown) and immediate idempotent probing via `TransportConnection::check_liveness()`.
  - Encoding outbound `fava_relay::ClientMessage` values with `fava_relay::encode` into WebSocket text frames and single-pass decoding of inbound WebSocket text frames with `fava_relay::decode` into `fava_relay::RelayMessage` values.
  - Skipping unreadable text frames and unhandled Nostr message types without ending the WebSocket session.
  - Ending both read and write halves of a session cleanly on peer WebSocket `Close`/disconnect or local `connection.close()`.
  - Runtime attachment and detachment of a synchronous raw wire-traffic callback (`TransportConnection::on_traffic`) on an open socket, serialized in exact local observation order, reporting raw incoming text before decoding, with zero buffering and zero overhead when detached.
  - Fetching a relay's NIP-11 document via `WebSocketTransport::document` as a single HTTP(S) `GET` request with `Accept: application/nostr+json` (mapping HTTP `404` to `Ok(None)` and other non-success / invalid JSON responses to `Err(TransportError)`).
- **Does NOT own**:
  - Relay protocol orchestration — no reconnection loops, backoff, REQ debouncing/sharing/covering, demand tracking, send retries, or NIP-42 AUTH policies (`fava-relay` owns those).
  - Relay pooling or per-URL registry (`fava-relay-pools` owns that).
  - Event signature or ID verification (`fava-events` owns ingest verification; transport passes decoded `RelayMessage::Event` values straight through).
  - Local-address or SSRF filtering (`127.0.0.1` / `localhost` / private IP blocking is explicitly excluded).
  - Traffic buffering, history queues, sequence counters, or display formatting (consumers such as the REPL own retention and rendering).
  - Separate NIP-11 or internal HTTP abstraction crates (`reqwest` is used directly behind `Transport::document`).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-06-25 07:53 | `digdig` `8309/transcript^1` | `nmp` | Apps need to set a `User-Agent` so relays know what app is connecting (flagged below as an open owner API decision). |
| 2026-07-13 06:36 | `digdig` `16492/transcript^103` (`019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`) | `nmp` | NIP-11 is a single HTTP call, not a stream. |
| 2026-08-12 19:26 | `digdig` `17541/transcript^12203` (`019ff067-4650-7720-9526-4a9bb2c3e9b7`) | `nmp` | Connecting to `ws://localhost` / `ws://127.0.0.1` is not a security vulnerability to over-index on. |
| 2026-08-17 15:15 | Claude `1a41c8d1-2303-4932-9eb3-76e98c9f111d` (`docs/specs/boundaries.md` L37) | `nmp` | Signature verification happens once, only at event ingest — never duplicated across layers. |
| 2026-08-19 09:22 | Claude `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f` (`docs/specs/relays.md` L173) | `nmp` | Break relay networking and relay query execution into distinct modules/responsibilities. |
| 2026-08-31 11:01 | `digdig` `1939/transcript^15` (`01a05778-1709-757a-8615-ff510ce0c0d4`) | `fava-old` | Decode relay frames in a single place rather than re-decoding across crates. |
| 2026-08-31 12:46 | `digdig` `1220/transcript^97` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | NIP-01 is mandatory; keeping the transport ignorant of NIP-01 is pointless. |
| 2026-09-02 05:12 | `digdig` `1220/transcript^10703` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | Do not over-validate or add artificial limits ("Rather under validate than over validate. Always"). |
| 2026-09-10 18:52 | `digdig` `794/transcript^2969` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | No `"Present"` wrapper on NIP-11 results — just show the document if it is there, or absent/error. |
| 2026-09-14 18:29 | `digdig` `164/transcript^3522` (`97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`) | `fava-new` | Relay/transport layer MUST NOT verify event signatures itself. |
| 2026-09-24 08:17 | `digdig` `140/transcript^830` (`7ec41cf4-7041-455e-a0e3-c30728765bf5`) | `fava-new` | Do not filter out `127.0.0.1` relays. |
| 2026-10-07 | `digdig` `5/transcript^3492` (`01a0fc2a-e960-7d72-9089-ad2ad6f04901`) | `fava-new` | Keep relay `NOTICE` messages as a feature and skip unreadable wire text in the transport without terminating the socket session. |
| 2026-11-04 | `digdig` `50701/transcript^112`, `^286`, `^437`, `^491`, `^559`, `^628`, `^731`, `^749` (`01a1a6bd-386e-72e0-8bba-2ddb32827aaa`) | `fava-new` | Runtime `on_traffic` attached directly to an active transport connection; exact wire-observation ordering with nothing missing or out of order; zero buffering in transport; zero cost when detached. |
| 2026-11-30 15:28 | Antigravity `728f8477-45a2-4260-b006-aa7aebf65cb6` (`docs/specs/blossom.md` L58) | `fava-new` | Keep HTTP client internal using a sensible external HTTP crate (`reqwest`) shared by Blossom and NIP-11; no separate NIP-11/HTTP crate. |
| 2026-12-03 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava-relay and fava-relay-pools`) | `fava-new` | Confirmed `30 s` idle WebSocket `Ping`, `10 s` `Pong`/inbound-activity timeout, `20 s` dial timeout, and app-triggered immediate liveness probing (`check_liveness`). |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and currently implemented in `fava-transport-websocket` are encoded in the executable Cucumber BDD suite (`crates/fava-transport-websocket/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Connect to a WebSocket relay and exchange typed NIP-01 frames (Priority: P1)

A caller connects `WebSocketTransport` to a real loopback `ws://` relay (including `127.0.0.1`), sends typed `ClientMessage` frames encoded as NIP-01 JSON text, receives decoded `RelayMessage` frames (including `EVENT` without signature verification, `NOTICE`, `OK`, and `EOSE`), continues seamlessly across unreadable text or unhandled frame types, and tears down cleanly when either side closes the socket.

**Why this priority**: Real WebSocket framing, single-pass NIP-01 decoding, resilience to unreadable text, and clean teardown are the core network contract `fava-relay` relies on.

**Independent Test**: Bind a real loopback `tokio::net::TcpListener` with `tokio-tungstenite::accept_async` and drive `WebSocketTransport::connect` directly across frame exchange, tampered-signature `EVENT` passthrough, unreadable/unhandled frames, peer `Close`, local `close()`, and connection failure.

**Acceptance Scenarios** (`crates/fava-transport-websocket/tests/features/websocket_transport.feature`):

1. **Given** a loopback WebSocket relay server on `127.0.0.1`, **When** `WebSocketTransport` connects, writes a `ClientMessage::Req` and a `ClientMessage::Close`, and the server replies with an `EVENT` carrying an invalid signature, a `NOTICE`, and an `EOSE`, **Then** the server receives the exact encoded JSON text frames and `incoming` yields the decoded `EVENT` (unverified), `NOTICE`, and `EOSE` in order. *(Maps to `FR-001`, `FR-002`, `FR-003`, `FR-006`)*
2. **Given** an open WebSocket transport session, **When** the server sends malformed non-JSON text, an unhandled `["AUTH","challenge"]` frame, and then a valid `NOTICE` and `EOSE`, **Then** the unreadable and unhandled frames are skipped without closing the socket and `incoming` delivers the `NOTICE` and `EOSE`. *(Maps to `FR-002`, `FR-004`)*
3. **Given** an open WebSocket transport session, **When** the peer sends a WebSocket `Close` frame with reason `"going away"`, **Then** `incoming` yields an error containing `"going away"` and subsequent `write` and `on_traffic` calls on that connection fail with a transport error. *(Maps to `FR-005`)*
4. **Given** an open WebSocket transport session, **When** the caller invokes `connection.close()`, **Then** the peer observes the connection ending and subsequent `write` and `on_traffic` calls fail with a transport error. *(Maps to `FR-005`)*
5. **Given** a closed loopback TCP port with no listening relay, **When** `WebSocketTransport::connect` dials that `ws://127.0.0.1` URL, **Then** connecting fails with a `TransportError`. *(Maps to `FR-001`, `FR-006`)*
6. **Given** an open WebSocket transport session with `on_traffic` attached, **When** the client calls `connection.check_liveness()`, **Then** the server immediately receives a WebSocket `Ping` frame and answers `Pong`, subsequent text frames continue on the same session, and zero control frames are reported to `on_traffic`. *(Maps to `FR-011`, `FR-012`)*

---

### User Story 2 - Attach and detach raw wire-traffic callbacks on a live socket (Priority: P1)

A caller attaches an `on_traffic` callback to an already-open WebSocket connection at runtime, observes every subsequent outgoing attempt (`Sending` -> `Sent`) and raw incoming text (`Received`, before decoding, including malformed and unhandled frames) tagged with the relay URL in exact local observation order with zero buffered pre-attachment history, detaches the callback without closing the socket, and may re-attach later on the same connection.

**Why this priority**: Pablo explicitly required exact, unbuffered, live-attachable wire inspection with zero overhead when detached.

**Independent Test**: Connect `WebSocketTransport` to a loopback WebSocket peer, exchange frames before attachment, attach `on_traffic(Some(...))`, exchange valid/unhandled/unreadable frames, detach via `on_traffic(None)`, exchange more frames, re-attach, and assert exact observed sequences.

**Acceptance Scenarios** (`crates/fava-transport-websocket/tests/features/wire_traffic_monitoring.feature`):

1. **Given** an open WebSocket transport session that has already exchanged a `CLOSE`/`EOSE` pair while unmonitored, **When** a caller attaches `on_traffic` on the live connection, writes `CLOSE "monitored"`, and the peer replies with raw `" [\"AUTH\", \"raw\"] "`, `"not json"`, and `"[\"EOSE\",\"monitored\"]"`, **Then** the callback receives no buffered pre-attachment traffic, reports the relay URL, and records `Sending` before `Sent` and each raw `Received` text verbatim before decoding in exact local order. *(Maps to `FR-007`, `FR-008`)*
2. **Given** a monitored WebSocket transport session, **When** the caller detaches `on_traffic(None)`, exchanges `CLOSE`/`EOSE` `"quiet"`, re-attaches `on_traffic`, and exchanges `CLOSE`/`EOSE` `"resumed"`, **Then** the same underlying socket handles all exchanges, `"quiet"` produces zero callbacks, and `"resumed"` is observed cleanly. *(Maps to `FR-007`, `FR-008`)*

---

### User Story 3 - Fetch a relay's NIP-11 document over HTTP (Priority: P1)

A caller fetches a relay's NIP-11 metadata document via `WebSocketTransport::document` without opening a WebSocket: the transport translates `ws://` to `http://`, sends a single HTTP `GET` with `Accept: application/nostr+json`, returns `Ok(Some(json))` on `200 OK` (preserving arbitrary fields), returns `Ok(None)` on `404 Not Found`, and returns `Err(TransportError)` on other non-success statuses or invalid JSON.

**Why this priority**: Keeps HTTP/NIP-11 I/O cleanly inside `fava-transport-websocket` so `fava-relay` stays `reqwest`-free while giving relays single-request HTTP document fetching.

**Independent Test**: Bind a loopback `tokio::net::TcpListener` serving raw HTTP responses (`200 OK` JSON, `404 Not Found`, `500 Internal Server Error`, and `200 OK` invalid JSON) and call `WebSocketTransport::document` with `ws://127.0.0.1:<port>`.

**Acceptance Scenarios** (`crates/fava-transport-websocket/tests/features/nip11_http.feature`):

1. **Given** a loopback HTTP server serving `200 OK` with JSON `{"name":"Fixture Relay","custom_field":42}`, **When** `WebSocketTransport::document` fetches `ws://127.0.0.1:<port>`, **Then** the server receives one HTTP `GET /` request with `Accept: application/nostr+json` and `document` returns `Some` containing `name = "Fixture Relay"` and `custom_field = 42`. *(Maps to `FR-006`, `FR-009`)*
2. **Given** a loopback HTTP server serving `404 Not Found`, **When** `WebSocketTransport::document` fetches that relay URL, **Then** it returns `Ok(None)`. *(Maps to `FR-010`)*
3. **Given** a loopback HTTP server serving `500 Internal Server Error`, **When** `WebSocketTransport::document` fetches that relay URL, **Then** it returns a `TransportError` mentioning `"500"`. *(Maps to `FR-010`)*
4. **Given** a loopback HTTP server serving `200 OK` with body `"<html>captive portal</html>"`, **When** `WebSocketTransport::document` fetches that relay URL, **Then** it returns a `TransportError`. *(Maps to `FR-010`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (WebSocket networking separated from relay protocol logic)**: `WebSocketTransport::connect(relay)` MUST open a real WebSocket connection to `relay` and return a `TransportSession` (or `TransportError` on dial failure), leaving reconnection, demand tracking, and subscription management to `fava-relay`.
  - Verbatim quote:
    > "for NDK I had to break responsibilities of relay's networking and relay's query execution into very distinct modules -- I would expect the same to hold here: how to aggregate subscriptions at the relay level, how to execute them, state of active subscriptions, etc, is a very different concern to networking with the relay"
    *(2026-08-19 09:22 UTC, Claude `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`, `docs/specs/relays.md` L173)*

- **FR-002 (Typed NIP-01 framing and single-pass decode)**: `WebSocketTransport` MUST encode outbound `ClientMessage` frames via `fava_relay::encode` and decode inbound text frames once via `fava_relay::decode` into `RelayMessage` (including `EVENT`, `EOSE`, `OK`, `CLOSED`, and `NOTICE`).
  - Verbatim quotes:
    > "nip01 IS nostr, and it is MANDATORY -- transport staying ignorant of nip-01 is completely pointless; if that's what costs these insane architecture then that's absolutely not worth it."
    *(2026-08-31 12:46 UTC, `digdig` `1220/transcript^97`)*
    > "I think there's a violation in it where frame decoding is happening in different crates, a crate provides the function to decode a frame, but shouldn't frames be decoded in a single place and then something happens so the frame that comes in goes to whatever needs that particular message from the relay in already encoded form?"
    *(2026-08-31 11:01 UTC, `digdig` `1939/transcript^15`)*
    > "\"remove the unused notice stream\" means that apps wouldn't be able to see NOTICE that relays send? that shouldn't be done, this is something we need to provide as a feature."
    *(2026-10-07, `digdig` `5/transcript^3492`)*

- **FR-003 (No signature verification in transport)**: `WebSocketTransport` MUST NOT verify event IDs or signatures; decoded `RelayMessage::Event` values MUST pass through to `incoming` so `fava-events` remains the single owner of verification.
  - Verbatim quotes:
    > "no, fava-relay MUST NOT check signatuer itself, not a fucking chance you moron"
    *(2026-09-14 18:29 UTC, `digdig` `164/transcript^3522`)*
    > "whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT"
    *(2026-08-17 15:15 UTC, Claude `1a41c8d1-2303-4932-9eb3-76e98c9f111d`, `docs/specs/boundaries.md` L37)*

- **FR-004 (Skip unreadable text and unhandled frames without dropping the socket)**: When a relay sends unreadable/malformed text or an unhandled Nostr frame type, `WebSocketTransport` MUST skip it and keep the same WebSocket session open for subsequent frames.
  - Verbatim quote:
    > "do send a subagent to work on the transport issue."
    *(2026-10-07, `digdig` `5/transcript^3492`, authorizing unreadable-text skipping in `fava-transport-websocket`; `docs/specs/relays.md` L916–920, A21)*

- **FR-005 (Clean bidirectional session teardown)**: A peer WebSocket `Close` frame (or socket read error / EOF) MUST surface a `TransportError` on `incoming` and stop the write side; a local `connection.close()` MUST stop both read and write tasks so later `write` and `on_traffic` calls return `Err(TransportError)` without hanging.
  - Provenance: `docs/specs/relays.md` A23 & L295 (2026-08-31 18:39 UTC: *"obviously anything should be able to know 'the connection to this relay was reseted' as a first class citizen"*).

- **FR-006 (No local-address filtering)**: `WebSocketTransport` MUST allow connecting to and fetching NIP-11 documents from loopback (`127.0.0.1` / `localhost`) and private addresses without SSRF filtering.
  - Verbatim quotes:
    > "* I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad"
    *(2026-09-24 08:17 UTC, `digdig` `140/transcript^830`)*
    > "nah, you are over-indexing, this is not a security vulnerability, I don't think, this is mostly, \"don't make the user try to publish to ws://localhost because someone left a stupid relay hint or something\" that's the \"protection\""
    *(2026-08-12 19:26 UTC, `digdig` `17541/transcript^12203`)*

- **FR-007 (Runtime `on_traffic` attach/detach on an existing socket with zero detached overhead)**: `TransportConnection::on_traffic(Some(callback))` MUST attach a callback to an already-open socket without reconnecting, and `on_traffic(None)` MUST detach it so unmonitored I/O executes with no monitoring work.
  - Verbatim quotes:
    > "do we have the api to attach an \"on_traffic\" to a relay after the fact? like once the relay is already connected?"
    *(2026-11-04, `digdig` `50701/transcript^286`)*
    > "so we pay a small penalty for something that would seldom be used; not qcceptable"
    *(2026-11-04, `digdig` `50701/transcript^437`)*
    > "why can't the transport be retrieved from the relay and an on_traffic() be attached then during runtime?"
    *(2026-11-04, `digdig` `50701/transcript^491`)*
    > "when there's no on_traffic installed then this will have no impact, right?"
    *(2026-11-04, `digdig` `50701/transcript^731`; confirmed `^749`: "go ahead meaning implement")*

- **FR-008 (Exact serialized observation ordering, raw text before decoding, and zero buffering)**: While `on_traffic` is attached, `WebSocketTransport` MUST invoke the callback synchronously with the relay URL for `Sending(raw_text)` followed by `Sent`/`SendFailed`, and `Received(raw_text)` before decoding (including unreadable and unhandled frames), serialized in local observation order, while buffering zero traffic history.
  - Verbatim quotes:
    > "of fundamnetal importance is that what I see on the repl is of the eact ordering as it's happening on the wire, and that nothing comes out of order, or is missing -- what would be the best way of doing this?"
    *(2026-11-04, `digdig` `50701/transcript^112`)*
    > "I dont want either relay, transport or websocket-transport crates to \"buffer\" the traffic; they should literally just call a callback with \"this was sent/received to/from relay x\" -- why are you overcomplicating things?"
    *(2026-11-04, `digdig` `50701/transcript^559`)*

- **FR-009 (Single HTTP(S) NIP-11 fetch with `Accept: application/nostr+json` and no artificial body cap)**: `WebSocketTransport::document(relay)` MUST fetch the relay's NIP-11 document as a single HTTP(S) `GET` request with `Accept: application/nostr+json` without opening a WebSocket, preserving arbitrary JSON fields with no artificial body size cap.
  - Verbatim quotes:
    > "doesn't \"observe relays\" sound like we are going to be watching for nip11 changes? nip11 is a single http call; not a stream"
    *(2026-07-13 06:36 UTC, `digdig` `16492/transcript^103`)*
    > "Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always"
    *(2026-09-02 05:12 UTC, `digdig` `1220/transcript^10703`)*
    > "5. keep internal for now; or if theres a sensible http external crate we should use we can use that in both blossom and nip11, etc"
    *(2026-11-30 15:28 UTC, Antigravity `728f8477-45a2-4260-b006-aa7aebf65cb6`, `docs/specs/blossom.md` L58)*

- **FR-010 (NIP-11 `404` maps to `Ok(None)`; other non-success or invalid JSON returns `Err`)**: `WebSocketTransport::document(relay)` MUST return `Ok(None)` for HTTP `404 Not Found` (no `"Present"` wrapper) and `Err(TransportError)` for any other non-success HTTP status or unparseable JSON body.
  - Verbatim quote:
    > "\"Present\" imagine calling it \"present\" ffs! Maybe \"loading\", maybe \"error\", but \"present\", just fucking show the document if it's fucking there"
    *(2026-09-10 18:52 UTC, `digdig` `794/transcript^2969`)*

- **FR-011 (Default-on WebSocket liveness `30 s` / `10 s`, `20 s` dial timeout, and deadlock-free teardown)**: `WebSocketTransport::connect` MUST bound `connect_async` at `20 s` (`CONNECT_DEADLINE`), and every open session MUST send a WebSocket `Ping` after `30 s` without an inbound non-Close frame and terminate with a `TransportError` if no inbound non-Close frame arrives within `10 s` (bounding the `Ping` write itself), stopping the session before non-blocking terminal `incoming` delivery and excluding `Ping`/`Pong` control frames from `on_traffic`.
  - Verbatim quote:
    > "I think for timing the recommendation is good
    > and for scope it would be worth having this dial timeout"
    *(2026-12-03, `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md` A67)*

- **FR-012 (Immediate idempotent liveness probe via `check_liveness`)**: `TransportConnection::check_liveness(&self)` MUST trigger an immediate WebSocket `Ping` probe bounded by the `10 s` deadline, remaining an idempotent no-op while a probe is already pending or after the session has stopped.
  - Verbatim quote:
    > "some platforms are able to know \"I just woke up\" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect?"
    *(2026-12-03, `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md` A68)*

### Key Entities

- **`WebSocketTransport`**: Cloneable, `Default` factory wrapping a shared `reqwest::Client`, implementing `fava_relay::Transport`.
- **`TransportSession`** (`fava-relay`): Returned by `connect()`, pairing `Arc<dyn TransportConnection>` with `mpsc::Receiver<Result<RelayMessage, TransportError>>`.
- **`TransportConnection`** (`fava-relay`): Active socket handle supporting `write(ClientMessage)`, `close()`, `on_traffic(Option<TrafficCallback>)`, and `check_liveness()`.
- **`Traffic<'a>`** (`fava-relay`): Borrowed synchronous wire observation (`Sending(&str)`, `Sent`, `SendFailed(&TransportError)`, `Received(&str)`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-transport-websocket` or encoded in its BDD suite:

- **Local-address / SSRF filtering (`127.0.0.1`, `localhost`, `192.168.*`, etc.)**: Explicitly excluded on 2026-08-12 (`17541/transcript^12203`) and 2026-09-24 (`140/transcript^830`).
- **Event signature or ID verification in transport**: Explicitly prohibited on 2026-08-17 (`boundaries.md` L37) and 2026-09-14 (`164/transcript^3522`); `fava-events` is the single owner.
- **Separate `fava-nip11` or internal HTTP abstraction crate**: Declined on 2026-11-30 (`docs/specs/blossom.md` L58); `reqwest` lives behind `Transport::document` so `fava-relay` never links `reqwest`.
- **Traffic buffering, history queues, or sequence counters**: Explicitly rejected on 2026-11-04 (`50701/transcript^559`).
- **Relay protocol logic inside transport**: Reconnection, backoff, REQ sharing/debouncing, demand counting, and NIP-42 AUTH policy belong to `fava-relay` (2026-08-19 `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f`).
- **Arbitrary NIP-11 body caps and unasked HTTP guardrails**: No 256 KiB / 1 MiB body caps, `redirect::Policy::none()`, `no_proxy()`, or strict NIP-11 field schemas (2026-09-02 `1220/transcript^10703`, `AGENTS.md`).

---

## Open Gaps & Flagged Issues *(Not in BDD)*

### Plan `005-relay-transport-reliability` Gaps (Verified in `src/`, Not Yet Landed)

1. **`TCP_NODELAY` is not enabled (`crates/fava-transport-websocket/src/connection.rs:276`)**: `open()` calls `tokio_tungstenite::connect_async(relay.as_str())`, which leaves Nagle's algorithm enabled (`disable_nagle = false`). Plan `005` FR-005 switches to `connect_async_with_config(relay.as_str(), None, true)`.
2. **NIP-11 URL scheme rewrite uses `.replacen` (`crates/fava-transport-websocket/src/lib.rs:40-43`)**: `.replacen("wss://", "https://", 1).replacen("ws://", "http://", 1)` corrupts URLs containing an embedded `ws://` in a path or query parameter (e.g., `wss://relay.example/?proxy=ws://foo`). Plan `005` FR-008 replaces it with `strip_prefix("wss://")` / `strip_prefix("ws://")`.
3. **Non-object JSON accepted as a NIP-11 document (`crates/fava-transport-websocket/src/lib.rs:64-66`)**: `serde_json::from_slice` returns `Ok(Some(value))` for valid non-object JSON (`null`, `true`, `123`, `[]`, `"ok"`). Plan `005` FR-008 rejects non-object JSON roots (`!value.is_object()`).
4. **Resolved (2026-12-03, `020-websocket-liveness-recovery`) — `read_loop` terminal-error deadlock when `incoming` is full**: `read_loop` now calls `session.stop()` before non-blocking `incoming.try_send` on terminal errors and selects `control.changed()` and liveness deadlines alongside `incoming.reserve()` for normal frames.
5. **Real-socket TCP / RFC 6455 fault test coverage**: Current tests exercise clean `accept_async` text frames, dial timeout, silent-socket Ping/Pong liveness recovery, and HTTP 200/404. Plan `005` FR-009 tracks adding raw loopback TCP/RFC 6455 fault tests for captive-portal HTTP 200 HTML on WS upgrade & NIP-11, mid-frame WS truncation + EOF, illegal opcode `[0x83, 0x00]`, abrupt TCP EOF/RST without Close frame, server-initiated `Ping -> Pong` on an idle writer, and fragmented text + binary frames.

### Owner-Gated Decisions (`docs/notes/nmp-audit/decisions.md` #3)

1. **Settled & built (2026-12-03, `020-websocket-liveness-recovery`) — Dial timeout (`20 s`) and default-on WebSocket `Ping`/`Pong` (`30 s` idle / `10 s` probe timeout bounding `Ping` write) + explicit `check_liveness()`**: Promoted to `FR-011` and `FR-012` above (`docs/specs/relays.md` A67–A68).
2. **App-configurable `User-Agent` header (still open)**: Requested in NMP (`8309/transcript^1`, 2026-06-25: *"ok, does nmp allow apps to set the user-agent so relays know what app it is? it needs to"*); currently omitted on WebSocket upgrades and NIP-11 HTTP requests pending public API confirmation.

---

## Underdefined / Agent-Chosen Details *(Not in BDD)*

These implementation details live in `crates/fava-transport-websocket/src/` and unit tests (`src/connection/tests.rs`), not in BDD, because they were agent-chosen rather than explicitly specified by Pablo:

1. **20-second NIP-11 HTTP deadline (`lib.rs:12`)**: `DOCUMENT_DEADLINE = Duration::from_secs(20)` (`docs/specs/relays.md` A23).
2. **Internal channel capacity of 32 (`connection.rs:280-281`)**: Bounded `mpsc::channel(32)` for writer commands and decoded incoming frames (`docs/specs/relays.md` A22).
3. **Static `Plain` vs `Arc<Monitor>` task handoff preserving in-flight writes (`connection.rs:178-412`)**: Switching monitoring mode finishes any partly written message with its original observer before acknowledging mode switch (covered by unit test `switching_finishes_the_existing_write_with_its_original_observer`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified, implemented user-described requirements (`FR-001` through `FR-010`) are covered by passing, unskipped executable Cucumber BDD scenarios across `crates/fava-transport-websocket/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded/superseded behaviors, unapproved owner-gated knobs, or out-of-crate responsibilities.
- **SC-003**: All Plan `005` gaps and owner-gated decisions are explicitly documented without modifying `crates/fava-transport-websocket/src/`, `Cargo.lock`, or `MODULE.bazel.lock`.
- **SC-004**: `cargo test -p fava-transport-websocket --test bdd`, `rustfmt --edition 2024 --check crates/fava-transport-websocket/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-transport-websocket --test bdd -- -D warnings` pass cleanly with zero warnings and zero forbidden terminology matches.
