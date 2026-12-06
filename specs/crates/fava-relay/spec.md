# Feature Specification: `fava-relay`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-relay`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, `docs/specs/relays.md`, and `docs/EXPLICIT_REQUIREMENTS.md`, including Pablo's 2026-12-01 ruling on not merging narrower filters into unconstrained broader filters). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-relay` owns one Nostr relay: its single connection while something needs it, NIP-01/NIP-42 wire framing (`ClientMessage`, `RelayMessage`, `encode`, `decode`), the `Transport` contract, REQ debouncing/sharing/covering/folding and progress tracking, event sends (`SendHandle` / `SendOutcome`), single-socket NIP-42 `AUTH` execution (`Relay::authentication()`, policy chain evaluation, direct kind `22242` signing via `fava-signer`), NIP-11 HTTP document fetching, and (unbuilt) `NOTICE` observation.

- **Owns**:
  - One relay's single-socket connection lifecycle (`Disconnected`, `Connecting`, `Connected`, `Retrying`), last connect error (`connect_error()`), global reconnect loop with backoff, and automatic disconnect when all demand drops.
  - NIP-01 and NIP-42 message encoding/decoding in one place and routing each decoded message to what it answers (`EVENT`, `EOSE`, `CLOSED`, `OK`, `AUTH`, `NOTICE`), plus the `Transport` / `TransportConnection` contract (including zero-overhead `on_traffic` access via `Relay::transport()`).
  - Relay-minted subscription IDs (`fava-<n>`), pre-send REQ debouncing (configurable at setup via `RelayBuilder::req_debounce`), compatible filter aggregation, open-subscription covering, single-holder backfill folding, `Req::progress()`, and ordered callbacks (`on_event_seen`, `on_eose`, `on_closed`).
  - Forwarding inbound `EVENT` frames directly to `fava-events` (`EventInput::record`) tagged with this relay's URL, and sequencing `EOSE`/`CLOSED` behind preceding events (`EventInput::settled`).
  - Event publishing on one relay (`Relay::send(event, account)`) with factual `OK true` / `OK false` outcomes and verbatim relay messages, plus rewriting held work across reconnects.
  - Single-socket NIP-42 `AUTH` execution: `Relay::authentication() -> Live<RelayAuthState>`, `RelayBuilder::auth_policies(...)`, `AuthenticationPolicy` / `Decline` chain evaluation, acting account (`Option<PublicKey>`) via `Relay::send(event, account)` and `ReqOptions::with_account`, direct kind `22242` construction and signing via `fava-signer` using the signer returned by the policy (retaining zero signers outside transient signing), verbatim `ClientMessage::Auth(event)` transmission (never forwarded to `fava-events`), `auth-required:` parking and retry on `OK true` (rewriting all open REQs and waiting sends), `Relay::account_match()` / `Relay::is_idle()` for `fava-relay-pools`, and reset on disconnect.
  - Lazy HTTP NIP-11 fetching (`Relay::nip11()`), caching across observers, and refreshing on subsequent connection opens.
- **Does NOT own**:
  - Socket I/O or HTTP client implementation (`fava-transport-websocket` owns network transport).
  - Relay registry / multi-`Relay` pooling per URL (`fava-relay-pools` owns per-URL `Relay` lookup, account-aware selection, idle extra pruning, and retention; `fava-relay::RelayPool` must not exist).
  - Event storage, cache queries, observer fan-out, or event id/signature verification (`fava-events` and `fava-event-store` own those; `Req` yields no events).
  - Relay selection, outbox routing, recent-check memory, relay scoring/ranking, blocklists, or local-address filtering (`fava-routing` / `fava-subscriptions`).
  - Durable publication orchestration, signer implementations, or app-level auth policy definitions such as NIP-65 `AcceptUserRelays` (`fava-publications`, `fava-signer`, `fava` / app policies).
  - NIP-45 `COUNT`, NIP-50 `search`, NIP-77 negentropy, or `supported_nips` gating.

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-13 06:26–06:36 | `digdig` `16492/transcript^9`, `^103` (`019f5a26-4e2d-77c2-b8dd-47cfdf6085ab`) | `nmp` | NIP-11 is a single HTTP call (not a stream), cached and shared across multiple consumers without firing repeated queries. |
| 2026-08-15 09:13 | `digdig` `17736/transcript^41869` (`019ffcc9-3998-74f0-871d-50085de385d7`) | `nmp` | Reconnecting to a relay resumes pending publishes and REQs waiting for that relay. |
| 2026-08-15 09:50 | `digdig` `17775/transcript^312` (`01a004c2-081b-7292-832b-14358e906033`) | `nmp` | Reconnect retry is global per relay (not one loop per waiting event). |
| 2026-08-17 15:52 | `digdig` `9060/transcript^47` (`7a5b9745-b2a1-4347-9890-ab3f9812f1c2`) | `nmp` | Apps must see the relay's verbatim message for both `OK true` and `OK false`. |
| 2026-08-17 20:27 | Claude `8cd692be-4e6d-425e-98e9-cd119b476aea` (`docs/specs/relays.md` L139) | `nmp` | Query collapsing happens at the relay level without filter hashing (superset rule later narrowed 2026-12-01). |
| 2026-08-19 09:22 | Claude `cf8ca4ba-5cf3-4eb8-9630-252e72d0560f` (`docs/specs/relays.md` L173) | `nmp` | Separate relay networking from relay query execution; drop obscure names like `"generation"` and `"lane"`. |
| 2026-08-24 06:13 | `digdig` `1217/transcript^7` (`00cd6715-1178-49ba-b832-935778b5f1c0`) | `fava-old` | Opening a request must never synchronously block on connecting to an offline relay. |
| 2026-08-31 11:01–18:39 | `digdig` `1939/transcript^15`, `1220/transcript^491`, `^922`, `^1132`, `^1170`, `^2558` | `fava-old` | Single-place NIP-01 frame decoding & routing; relay verbs (`event`/`req`) instead of leaked envelopes; duplicate in-flight sends allowed; drop `"regroup"` and `"generation"`; combine pending REQs only before execution. |
| 2026-09-01 14:58 | `digdig` `1220/transcript^8120` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | Authenticator never opens its own connection; AUTH runs on the relay's own connection. |
| 2026-09-02 05:12 | `digdig` `1220/transcript^10703` (`034e23e7-a971-407d-9e19-00326637f8f9`) | `fava-old` | No artificial caps or over-validation ("Rather under validate than over validate. Always"). |
| 2026-09-09 12:30–21:09 | Codex `01a084f9-a50f-7081-bf8f-e82609065468` (`docs/specs/relays.md` L462–545) | `fava-new` | Demand opens connections and releases them when zero takers remain; pending REQs merge within original debounce deadline; split `fava-relay` and `fava-relay-pools`. |
| 2026-09-10 18:35–20:11 | `digdig` `794/transcript^2935`, `^2969`, `^3192` (`d79e31a4-8ffd-46b9-962f-8ad96cbc2317`) | `fava-new` | Rejected sends end immediately with reason; dropped socket resends on reconnect; REQ has Pending/Active/Closed and `eose` flag (no Connecting/Writing); `relay.nip11()` with no `"Present"` wrapper. |
| 2026-09-14 12:03–18:35 | `digdig` `164/transcript^1490`, `^1621`, `^1664`, `^3522`, `^3555` (`97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`) | `fava-new` | Sent REQs are never replaced for another request; open REQs `"SHALL NOT grow"` rejected; partial cover `b,c - a,b = [c]`; no direct readers on `relay.req()`, all events go to `fava-events`; `fava-relay` never verifies signatures. |
| 2026-09-15 13:23–15:06 | `digdig` `1189/transcript^787` (`01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`) | `fava-new` | NIP-11 belongs to `fava-relay`, not pool; single-pass JSON decode; keep `fava-relay-pools` separate; remove NIP-50 search. |
| 2026-10-07 | `digdig` `5/transcript^3492` (`01a0fc2a-e960-7d72-9089-ad2ad6f04901`) | `fava-new` | Keep relay `NOTICE` stream as a feature; unreadable text skipped without ending session. |
| 2026-10-22 | `docs/EXPLICIT_REQUIREMENTS.md` L63–69 | `fava-new` | Delete event counting (`COUNT`) everywhere. |
| 2026-10-28 | `digdig` `48804/transcript^518` (`4ed5a496-1d85-48f1-9b3e-c63d68aac70a`) | `fava-new` | Keep the last connect error reason on `Relay` (`connect_error()`). |
| 2026-10-30 | `digdig` `48767/transcript^2222` (`2fdb8c24-2155-469d-bee7-e26d60d8f42e`) | `fava-new` | Apps must see `EOSE` only after events sent before it have settled. |
| 2026-11-02 | `digdig` `48909/transcript^892`, `^1357` (`712e860f-5488-43a6-9942-abf137dc2803`) | `fava-new` | Late joiners receive `EOSE` immediately; `groupable(false)` opts out of sharing; `on_event_seen`/`on_eose`/`on_closed` callbacks; connections stay unattributed until NIP-42 AUTH succeeds. |
| 2026-11-03 | `digdig` `49112/transcript^1571` (`286bb328-7c4d-4fdc-93cc-c21851388bd8`) | `fava-new` | Four connection states on `Relay::connection()`: `Disconnected`, `Connecting`, `Connected`, `Retrying`. |
| 2026-11-04 | `digdig` `49094/transcript^3165`, `^3383` (`8e21731b-60c2-40e5-b578-f0480060d412`) & Codex `01a1a6bd` | `fava-new` | Growing single-holder REQ folds backfills into a new REQ (`limit: 1`, logical filter kept) and closes old REQs on its `EOSE`; separate REQs never merge post-send; setup-time debounce length; zero-overhead `Relay::transport()` / `on_traffic`. |
| 2026-11-09 | Codex `01a1bfe2-05e1-7f43-96de-4f4dfe7d6518` (`docs/EXPLICIT_REQUIREMENTS.md` L936–960) | `fava-new` | Intra-crate `fava-relay` BDD scenarios for debounced author aggregation, refcounted close on final drop, and non-grouping of `limit` filters. |
| 2026-12-01 | `docs/specs/relays.md` L1139–1149, `docs/EXPLICIT_REQUIREMENTS.md` L926–932 | `fava-new` | **Narrows 2026-08-17 superset rule**: `{kinds:[1], authors:[a]}` and `{kinds:[1]}` MUST NOT merge into one REQ (relay default limits on `{kinds:[1]}` can starve author `a`). |
| 2026-12-03 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava-relay and fava-relay-pools`) | `fava-new` | Added `TransportConnection::check_liveness(&self) {}` and `Relay::check_connection(&self)` for app-triggered wake/online connectivity checks. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo and currently implemented in `fava-relay` are encoded in the executable Cucumber BDD suite (`crates/fava-relay/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Connect lazily on demand, reconnect with shared backoff, and disconnect when idle (Priority: P1)

A caller creates a `Relay` and observes its state without triggering network I/O; placing a `Req` or `SendHandle` starts connecting asynchronously in the background; failed attempts share one global reconnect loop with growing backoff while exposing `connect_error()`; reconnecting rewrites held REQs and pending sends; dropping the final demand closes the connection automatically.

**Why this priority**: Lazy demand-driven connectivity and non-blocking shared reconnection are the foundation of `fava-relay`'s runtime model.

**Independent Test**: Drive a `Relay` against `MockTransport` (normal and stepped) on a paused Tokio clock, verifying connection states, attempt counts, backoff delays, error clearing, rewrite on reconnect, and idle disconnect.

**Acceptance Scenarios** (`crates/fava-relay/tests/features/connection_lifecycle.feature`):

1. **Given** a fresh relay for `"wss://relay1.example"`, **When** a caller passively observes `connection()` and `subscriptions()`, **Then** state is `Disconnected` with `0` connection attempts; **When** Alice opens a request, **Then** state becomes `Connected` with `1` attempt; **When** Alice drops her request, **Then** state becomes `Disconnected`. *(Maps to `FR-001`, `FR-002`)*
2. **Given** a fresh stepped relay, **When** Alice and Bob each send a note and two consecutive connection attempts fail, **Then** both waiting sends share one global reconnect loop (`Retrying`, `connect_error()` set, 1 attempt at failure 1, no retry at 199 ms, 2nd attempt at 200 ms, no retry at 399 ms, 3rd attempt at 400 ms), and when the 3rd attempt succeeds, state becomes `Connected` and `connect_error()` clears. *(Maps to `FR-003`, `FR-004`)*
3. **Given** a fresh stepped relay with a held request and an unanswered send written on connection 1, **When** the connection drops, 100 ms elapse, and connection 2 succeeds, **Then** the relay rewrites both the held `REQ` (with the same subscription ID) and the unanswered `EVENT`. *(Maps to `FR-005`)*
4. **Given** a fresh stepped relay, **When** `check_connection()` is called while `Disconnected`, **Then** it is a no-op with `0` attempts; **When** it is called while `Retrying` after failed attempts, **Then** backoff ends immediately and consecutive failures reset so a subsequent failure waits `200 ms`; **When** it is called while `Connected`, **Then** `TransportConnection::check_liveness()` is invoked once. *(Maps to `FR-020`)*

---

### User Story 2 - Share, cover, debounce, and fold REQs without replacing open REQs for other demands (Priority: P1)

Multiple callers request filters from the same relay: compatible filters arriving within the debounce window merge before sending; `limit` filters and `groupable: false` requests stay separate; open REQs stay alive until their last holder drops and are never merged/replaced for another request; partial overlaps against open REQs send only the uncovered difference; late joiners get `EOSE` immediately; narrower pending filters do not merge into later unconstrained broader filters; and a growing single-holder request folds backfilled subscriptions into one new `REQ` on `EOSE`.

**Why this priority**: Relay-level REQ sharing and folding minimize redundant wire subscriptions while preserving exact per-caller isolation and avoiding event starvation.

**Independent Test**: Run timed request sequences against a connected `MockTransport` relay with a 5 ms debounce and stepped `EOSE`/`CLOSE` verification.

**Acceptance Scenarios** (`request_grouping.feature` & `request_lifecycle.feature`):

1. **Given** `relay1` is connected with a 5 ms debounce, **When** Alice requests `kinds:[1], authors:[alice]` and 1 ms later Bob requests `kinds:[1], authors:[bob]`, and 5 ms elapse since Alice's request, **Then** `relay1` receives one `REQ` with `kinds:[1], authors:[alice, bob]`. *(Maps to `FR-011`)*
2. **Given** Alice and Bob share `"shared"` (`kinds:[1], authors:[alice, bob]`), **When** Alice releases her request, **Then** no `CLOSE` and no replacement `REQ` is sent; **When** Bob releases his request, **Then** `relay1` receives one `CLOSE` for `"shared"`. *(Maps to `FR-011`)*
3. **Given** `relay1` is connected with a 5 ms debounce, **When** Alice requests `kinds:[1], authors:[alice], limit:10` and 1 ms later Bob requests `kinds:[1], authors:[bob], limit:10`, **Then** `relay1` receives two separate `REQ`s. *(Maps to `FR-011`)*
4. **Given** Alice holds a groupable request and Bob holds a `groupable: false` request for the same filter, **Then** they get separate `REQ`s and independent `CLOSE` lifetimes. *(Maps to `FR-011`)*
5. **Given** `kinds:[1], authors:[alice, bob]` is open on `relay1`, **When** Carol requests `kinds:[1], authors:[bob, carol]`, **Then** `relay1` sends only `[carol]` as a second `REQ` and increments holders on `[alice, bob]` to `2`. *(Maps to `FR-010`)*
6. **Given** `[alice, bob]` is already sent on `relay1`, **When** Carol later requests `[carol]`, **Then** `relay1` sends a separate `REQ` for `[carol]` without modifying `[alice, bob]`. *(Maps to `FR-011`)*
7. **Given** Alice's request on `relay1` has already received `EOSE`, **When** Bob joins with equal filters and an `on_eose` callback, **Then** Bob's progress is `Active` with `eose = true`, `on_eose` fires once immediately, and no second `REQ` is written. *(Maps to `FR-012`)*
8. **Given** `relay1` is connected with a 5 ms debounce, **When** Alice requests `kinds:[1], authors:[alice]` and 1 ms later Bob requests unconstrained `kinds:[1]`, **Then** `relay1` receives two separate `REQ`s (forward order of the 2026-12-01 ruling). *(Maps to `FR-013`)*
9. **Given** Alice holds a single-holder request for `#e:[a, b, c]` that has reached `EOSE`, **When** she updates filters to `#e:[a, b, c, d]`, **Then** the relay sends a backfill `REQ` for `#e:[d]`; after that `REQ` receives `EOSE`, the relay immediately writes a new fold `REQ` under a new ID for `#e:[a, b, c, d]` with `limit: 1` without closing the old subscriptions yet; after the fold `REQ` receives `EOSE`, both old subscriptions receive `CLOSE` and the fold subscription stays open with `1` holder and no `limit` on its logical filter. *(Maps to `FR-014`)*

---

### User Story 3 - Track `Pending`/`Active`/`Closed` states, ordered `EOSE`, and direct `fava-events` routing (Priority: P1)

A caller observes a `Req`'s wire progress (`Pending`, `Active`, `Closed(reason)`) and `eose` flag while all inbound `EVENT` frames flow directly to `fava-events` ahead of `EOSE`, the request stays open after `EOSE` for live events, and a relay-initiated `CLOSED` reports the exact reason and resets on reconnect.

**Why this priority**: Subscriptions and routers depend on accurate per-relay `EOSE`/`CLOSED` signals ordered after preceding events without `fava-relay` buffering or fanning out events.

**Independent Test**: Use a stepped relay with a held `EventInput::settled` queue to verify event-before-EOSE ordering, post-EOSE live delivery, and `CLOSED` transition plus reconnect recovery.

**Acceptance Scenarios** (`crates/fava-relay/tests/features/request_lifecycle.feature`):

1. **Given** a fresh stepped relay with a held event sink, **When** Alice opens a request, **Then** progress is `Pending (eose: false)`; after connect and `REQ` write, progress becomes `Active (eose: false)`; after the relay sends `EVENT "stored-note"` and `EOSE`, the event sink holds `"stored-note"` tagged with the relay URL while progress remains `eose: false` until the sink settles; after settling, progress becomes `Active (eose: true)` and a later `"live-note"` event still reaches the event sink while `Active (eose: true)`. *(Maps to `FR-006`, `FR-007`, `FR-008`)*
2. **Given** a fresh stepped relay holding Alice's request (with `on_closed`) and Bob's request, **When** the relay sends `CLOSED "rate-limited: slow down"` for Alice's subscription, **Then** Alice's progress becomes `Closed("rate-limited: slow down") (eose: false)` and `on_closed` receives `"rate-limited: slow down"`; when the connection drops, Alice resets to `Pending (eose: false)`, and on reconnect both REQs are rewritten and Alice becomes `Active (eose: false)`. *(Maps to `FR-009`)*

---

### User Story 4 - Send events and receive factual `OK true` / `OK false` outcomes (Priority: P1)

A caller sends a signed event through `Relay::send(event)`, receiving the relay's exact `OK` acceptance or refusal message, re-emitting accepted events to `fava-events`, allowing concurrent sends of the same event, and disconnecting once idle.

**Why this priority**: Publications need truthful, verbatim relay `OK` outcomes without extra envelope construction or artificial duplicate-send rejections.

**Independent Test**: Drive `Relay::send` against a stepped `MockTransport` for `OK true`, `OK false`, and concurrent duplicate sends.

**Acceptance Scenarios** (`crates/fava-relay/tests/features/event_sending.feature`):

1. **Given** a fresh stepped relay, **When** Alice sends note `"hello nostr"`, the relay connects, writes `EVENT`, and replies `OK true "stored: ok"`, **Then** `SendHandle` resolves to `Accepted { message: "stored: ok" }`, `"hello nostr"` is emitted to the event sink tagged with `"wss://relay1.example"`, and the relay disconnects to `Disconnected`. *(Maps to `FR-015`)*
2. **Given** a fresh stepped relay, **When** Alice sends note `"nope"` and the relay replies `OK false "blocked: spam"`, **Then** `SendHandle` resolves to `Refused { message: "blocked: spam" }`, `0` events are emitted to the sink, and only `1` `EVENT` was written. *(Maps to `FR-015`)*
3. **Given** a fresh stepped relay, **When** Alice sends `"shared-event"` twice concurrently and the relay replies `OK true "saved"`, **Then** both `SendHandle`s resolve to `Accepted { message: "saved" }`. *(Maps to `FR-016`)*

---

### User Story 5 - Fetch NIP-11 lazily over HTTP and refresh on connect (Priority: P2)

A caller reads `Relay::nip11()` to fetch a relay's NIP-11 document over HTTP without opening a WebSocket, sharing the cached result across observers, refreshing whenever a connection opens, keeping the previous document if a refresh fails, and reporting an explicit error when a relay serves no document.

**Why this priority**: Apps display relay metadata (name, avatar, description) before connecting and must not fire duplicate HTTP fetches per UI widget.

**Independent Test**: Drive `Relay::nip11()` against a stepped `MockTransport` answering `DocumentFetch` calls before connect, on connect, on failed refresh, and with `Ok(None)`.

**Acceptance Scenarios** (`crates/fava-relay/tests/features/nip11.feature`):

1. **Given** a fresh stepped relay, **When** a caller calls `relay.nip11()`, **Then** it starts as loading (`None`), connection stays `Disconnected` with `0` attempts; when the HTTP fetch answers with `"Relay One"` and Alice's `self` key, `nip11()` resolves to that `RelayDocument`; a second `relay.nip11()` immediately reads `"Relay One"` with `0` connection attempts. *(Maps to `FR-017`)*
2. **Given** `nip11()` resolved to `"Version 1"`, **When** Alice opens a request and the relay connects, **Then** a refresh fetch updates `nip11()` to `"Version 2"`; when the relay reconnects and that refresh fails with `"timeout"`, `nip11()` preserves `"Version 2"`. *(Maps to `FR-018`)*
3. **Given** a fresh stepped relay, **When** a caller calls `relay.nip11()` and the transport returns `Ok(None)`, **Then** `nip11()` resolves to `Err("relay serves no NIP-11 document")`. *(Maps to `FR-017`)*

---

### User Story 6 - Single-socket NIP-42 authentication on the relay's own connection (Priority: P1)

A `Relay` configured with `RelayBuilder::auth_policies(...)` handles `RelayMessage::Auth { challenge }` and `auth-required:` refusals (`CLOSED` / `OK false`) on its own socket, publishes live `Relay::authentication() -> Live<RelayAuthState>`, evaluates policies sequentially, signs kind `22242` `ClientMessage::Auth(event)` via `fava-signer` without leaking it to `fava-events`, parks waiting REQs and sends while interactive policies run and unrelated traffic flows, rewrites all open REQs and waiting sends on `OK true`, ends waiting work with the refusal reason on decline or `OK false`, avoids re-authenticating once settled, and resets cleanly on disconnect.

**Why this priority**: NIP-42 gates both private reads and publishing on auth-requiring relays and must stay strictly single-socket inside `fava-relay` without leaking auth state into `ReqState` or `SendOutcome`.

**Independent Test**: Drive a stepped `MockTransport` relay with interactive, auto-approving, declining, and chained `AuthenticationPolicy` instances via `crates/fava-relay/tests/features/authentication.feature`.

**Acceptance Scenarios** (`crates/fava-relay/tests/features/authentication.feature`):

1. **Proactive AUTH**: **Given** an interactive auth policy and an open REQ by Alice, **When** the relay sends `AUTH "proactive-challenge"` and the policy approves as Alice, **Then** `Relay::authentication()` transitions `Requested` → `Authenticating(alice)` → `Authenticated(alice)` on `OK true`, a kind `22242` `AUTH` event is written, the open REQ is rewritten under the same subscription ID, and `0` events enter the event sink. *(Maps to `FR-019`)*
2. **`CLOSED auth-required:` recovery**: **Given** an auto-authenticating relay and Alice's REQ with callbacks, **When** the relay sends `CLOSED "auth-required: login first"` and `AUTH "closed-challenge"` and accepts `AUTH`, **Then** Alice's `ReqProgress` never enters `Closed` (`on_closed` never fires), the REQ is rewritten under the same ID, and subsequent `EVENT` + `EOSE` deliver normally. *(Maps to `FR-019`)*
3. **Async policy prompt while unrelated reads flow**: **Given** an interactive auth policy and Alice's send refused with `"auth-required: auth to write"` + `AUTH`, **Then** `Relay::authentication()` is `Requested` and Alice's send stays pending while Bob's unrelated REQ receives `EVENT` + `EOSE`; when the policy approves Alice and `AUTH` receives `OK true`, Alice's event is rewritten and resolves to `Accepted`. *(Maps to `FR-019`)*
4. **Policy decline ends waiting work**: **Given** a declining policy (`Decline`) with Alice's waiting REQ and send, **When** `AUTH` arrives, **Then** the waiting send resolves to `Refused` with its `"auth-required: no write"` message, the waiting REQ becomes `Closed("auth-required: no read")` (`on_closed` fires), and `Relay::authentication()` becomes `Rejected`. *(Maps to `FR-019`)*
5. **Relay `AUTH` `OK false` ends waiting work with the `AUTH` refusal message**: **When** the relay rejects `AUTH` with `"restricted: banned"`, **Then** waiting sends resolve to `Refused("restricted: banned")`, waiting REQs become `Closed("restricted: banned")`, and `Relay::authentication()` becomes `Rejected("restricted: banned")`. *(Maps to `FR-019`)*
6. **Ordered policy chain**: **Given** a chain where policy 1 returns `None` and policy 2 approves as Alice, **Then** evaluation skips `None` and stops at the first `Some(decision)`. *(Maps to `FR-019`)*
7. **No loop after settlement**: **Given** a socket already `Authenticated(alice)`, **When** a subsequent `CLOSED "auth-required: still denied"` arrives, **Then** the REQ transitions immediately to `Closed("auth-required: still denied")` and the policy is not invoked again. *(Maps to `FR-019`)*
8. **Reconnect reset**: **Given** a socket whose auth was declined on connection 1, **When** the connection drops and reconnects, **Then** `Relay::authentication()` resets to `Unauthenticated`, declines clear, and a fresh `AUTH` on connection 2 authenticates cleanly. *(Maps to `FR-019`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Lazy, non-blocking connect on demand)**: Observing a `Relay` (`connection()`, `subscriptions()`, `connect_error()`) MUST NOT open a connection. Creating demand (`Relay::request` or `Relay::send`) MUST return immediately and start connecting in the background.
  - Verbatim quotes:
    > "The problem where running a simple observe would create relay connection right of the gate and, you know, in a synchronous way and all that stuff where if the relay is not online, it blocks the app and whatnot."
    *(2026-08-24 06:13 UTC, `digdig` `1217/transcript^7`)*
    > "the moment a demand for a relay comes, completely irrespective of its a REQ or whatever, the connection process begins!"
    *(2026-09-09 20:42 UTC, Codex `01a084f9-a50f-7081-bf8f-e82609065468`, `docs/specs/relays.md` L525)*

- **FR-002 (Automatic disconnect when idle & four connection states)**: `Relay::connection()` MUST report `Disconnected`, `Connecting`, `Connected`, or `Retrying` and disconnect automatically when no demand remains.
  - Verbatim quotes:
    > "When the publishing is done or abandoned for some reason (e.g. the user cancels the publishing) the demand for that connection is removed."
    *(2026-09-09 12:30 UTC, Codex `01a084f9-a50f-7081-bf8f-e82609065468`, `docs/specs/relays.md` L462)*
    > "do we have any widget that shows relays in the pool? I would like it mounted to it shows in the status bar whatever relays we have in the pool and something like [connected-indicator] x [connecting-indicator] y....\" and whatever other states"
    *(2026-11-03, `digdig` `49112/transcript^1571`; confirmed four states with `Disconnected`)*

- **FR-003 (Single global reconnect loop with backoff)**: A relay MUST run one shared reconnect loop with growing backoff across consecutive connection failures, regardless of how many operations wait on it, and reset backoff after a successful connection.
  - Verbatim quotes:
    > "the relay retry is global, right? if two events are waiting to be published against r1 we don't try to reconnect twice per cycle, right?"
    *(2026-08-15 09:50 UTC, `digdig` `17775/transcript^312`)*
    > "Don't hammer relays the instant the app reopens: yes, obviously"
    *(2026-08-18 21:01 UTC, Claude `7a5b9745-b2a1-4347-9890-ab3f9812f1c2`, `docs/specs/relays.md` L155)*

- **FR-004 (Expose last connect failure)**: `Relay::connect_error()` MUST retain the transport error from the latest failed connection attempt and clear it when a connection opens.
  - Verbatim quote:
    > "yes, keep the reason it didnt connect I guess"
    *(2026-10-28, `digdig` `48804/transcript^518`)*

- **FR-005 (Reconnect resumes held work)**: Reconnecting MUST rewrite every retained `REQ` (same subscription ID and filters) and every unanswered `SendHandle`.
  - Verbatim quotes:
    > "in my mind, reconnecting to r2 should have as a side effect the attempt to publish anything that we is in the publishing queue (and for that matter REQing queue) waiting for r2 to become available."
    *(2026-08-15 09:13 UTC, `digdig` `17736/transcript^41869`)*
    > "\"resend path\" => simple, if we tried to write the \"EVENT\" into the websocket and the websocket died or whatever, whenever the relay reconnects that would fire off the sending in the exact same way."
    *(2026-09-10 18:35 UTC, `digdig` `794/transcript^2935`)*

- **FR-006 (Request states and EOSE flag)**: `Req::progress()` MUST expose `ReqState::{Pending, Active, Closed(String)}` beside an `eose: bool` flag (never `Connecting` or `Writing`); `EOSE` MUST NOT close or end the request, and disconnect MUST reset progress to `Pending` (`eose: false`).
  - Verbatim quote:
    > "the relay is either connected or not, if it's not connected then any req that lands there is on pending, and when the relay connects it's sent to the relay, there is no \"connecting\" state for REQ, there is no \"writing\" state for REQ... we do want to know \"did it send EOSE?\" but that's not a state, that's a flag on the query."
    *(2026-09-10 18:52 UTC, `digdig` `794/transcript^2969`)*

- **FR-007 (Single-pass decode & direct `fava-events` routing without verification)**: Inbound relay messages MUST be decoded once into typed NIP-01 frames; `EVENT` frames MUST go directly to `EventInput::record` tagged with the relay URL, with no direct event readers on `Req` and no signature verification in `fava-relay`.
  - Verbatim quotes:
    > "there should be NO readers of relay.req() -- it doesnt send events to consumers -- they go through fava-events always"
    *(2026-09-14 18:30 UTC, `digdig` `164/transcript^3555`)*
    > "no, fava-relay MUST NOT check signatuer itself, not a fucking chance you moron"
    *(2026-09-14 18:29 UTC, `digdig` `164/transcript^3522`)*
    > "shouldn't frames be decoded in a single place and then something happens so the frame that comes in goes to whatever needs that particular message from the relay in already encoded form?"
    *(2026-08-31 11:01 UTC, `digdig` `1939/transcript^15`)*

- **FR-008 (`EOSE` ordered after preceding events)**: A request's `eose` flag and `on_eose` callback MUST only become observable after every event the relay sent before `EOSE` has settled through `EventInput`.
  - Verbatim quote:
    > "EOSE needs to be seen by apps in the right order, yes"
    *(2026-10-30, `digdig` `48767/transcript^2222`)*

- **FR-009 (`CLOSED` reason and per-connection recovery)**: A relay `CLOSED` frame MUST set `ReqState::Closed(message)` (`eose: false`) and invoke `on_closed(&message)` with the relay's reason; a reconnect MUST reset the retained request to `Pending` and rewrite it.
  - Verbatim quote:
    > "it can go into maybe some \"limited\" or \"restricted\", whatever the fuck nip-01 says about relays closing a REQ."
    *(2026-09-10 18:52 UTC, `digdig` `794/transcript^2969`; `on_closed -> yes` 2026-11-02)*

- **FR-010 (Partial covering against open subscriptions)**: When a new groupable filter overlaps part of an open subscription (e.g., `[bob, carol]` against open `[alice, bob]`), `fava-relay` MUST reference the open subscription and send only the uncovered difference (`[carol]`).
  - Verbatim quote:
    > "If relay1 already has ids a,b subscribed and a new subscription comes for ids b,c the b,c - a,b = [c] because the subscription as it will execute in the relay is not empty (ie it’s not already covered) it executes as [c] and refcount++ the a,b subscription"
    *(2026-09-14 12:17 UTC, `digdig` `164/transcript^1664`)*

- **FR-011 (Debounced pre-send grouping, non-grouping of `limit` / `groupable: false`, refcounted lifetime, no post-send merge)**: Compatible pending filters arriving within the setup-time debounce window (without extending the original deadline) MUST aggregate into one `REQ` under a relay-minted `fava-<n>` ID; filters with `limit` MUST NOT merge with distinct filters; `groupable: false` requests MUST keep their own subscription; a shared subscription MUST stay open without `CLOSE` or replacement until its last holder drops; and once sent, a subscription MUST NOT be merged or replaced for another request.
  - Verbatim quotes:
    > "I don’t want REQ merging after they’ve been executed!!!! They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce)... Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!!"
    *(2026-09-14 12:03 UTC, `digdig` `164/transcript^1490`)*
    > "what I said is that subscription on relay1 with \"#e\":[1,2] should NOT merge with \"#e\":[3]; once sub1 and sub2's where grouped in a single REQ, we don't try to merge them with sub3's demand."
    *(2026-11-04, `digdig` `49094/transcript^3383`)*
    > "fava-feed should proviade a \"don't group me with other subsciptions\" and that's it, something like subscribe(....).groupable(false)"
    *(2026-11-02, `digdig` `48909/transcript^1357`)*
    > "when a subscription is sent to relay1 with something like kinds:[1], authors:[alice] and 1ms later, to the same relay it gets kinds:[1], authors:[bob] -- it should aggregate as one subscription with kinds:[1],authors:[alice,bob] ... when the filter includes a limit is not grouped"
    *(2026-11-09, Codex `01a1bfe2-05e1-7f43-96de-4f4dfe7d6518`, `docs/EXPLICIT_REQUIREMENTS.md` L938–940)*

- **FR-012 (Late joiner receives `EOSE` immediately)**: A groupable request that joins an open subscription already past `EOSE` MUST NOT send a new `REQ` and MUST receive `eose = true` / `on_eose` immediately.
  - Verbatim quote:
    > "let's KISS; no special treatment for late joiners; they get EOSE immediately"
    *(2026-11-02, `digdig` `48909/transcript^892`)*

- **FR-013 (Narrower filters do not merge into broader unconstrained filters)**: `{kinds:[1], authors:[a]}` and `{kinds:[1]}` MUST NOT merge into a single `REQ` (forward order verified in BDD; reverse order flagged below under Open Gaps).
  - Verbatim quote:
    > "\"Absorb strictly contained unwritten pending REQs during the 5 ms debounce window so {kinds:[1], authors:[a]} followed by {kinds:[1]} sends one REQ instead of two (no live-REQ regrouping).\"
    > that's incorrect; those two REQs shouldn't merge into one. (otherwise the one that asked for kinds:1 of author a will potentially get less events than it expected"
    *(2026-12-01, `docs/specs/relays.md` L1141–1143, `docs/EXPLICIT_REQUIREMENTS.md` L930–932)*

- **FR-014 (Single-holder growing REQ folds on `EOSE`)**: When a single-holder request grows its filter array (e.g., `#e: [a, b, c]` -> `[a, b, c, d]`), after backfilling `[d]` reaches `EOSE`, `fava-relay` MUST open a new `REQ` under a new ID for the full logical filter with wire `limit: 1` (keeping the logical filter without `limit` for future grouping) and `CLOSE` both old subscriptions only after the new `REQ` reaches `EOSE`.
  - Verbatim quotes:
    > "ok, then we can just close sub2; create a new subscription with the full filter ([a,b,c,d]) with limit:0 -- when it eoses, then we close sub1?"
    *(2026-11-04, `digdig` `49094/transcript^3165`; same day confirmed `limit: 1`, closing both on `EOSE`, and folding on every addition)*
    > "the fact that we executed on the relay adding a `limit` shouldn't be factored in when finding subscriptions we can group on"
    *(2026-11-04, `docs/specs/relays.md` L728)*

- **FR-015 (Factual `OK true` and `OK false` outcomes with verbatim messages)**: `Relay::send(event)` MUST resolve to `SendOutcome::Accepted { message }` on `OK true` (re-emitting the event to `EventInput::record`) or `SendOutcome::Refused { message }` on `OK false` (no retry, no re-emit), carrying the relay's exact message.
  - Verbatim quotes:
    > "1. apps need to be able to show exactly what the relay responded both with ok=true and ok=false"
    *(2026-08-17 15:52 UTC, `digdig` `9060/transcript^47`)*
    > "\"Resending those just repeats the same failure.\" => if the relay rejects the deliver it's not \"waiting\" its not \"stopped\", it's rejected... and with a reason (whatever the relay said)"
    *(2026-09-10 18:35 UTC, `digdig` `794/transcript^2935`)*

- **FR-016 (Duplicate concurrent sends allowed)**: Concurrent `Relay::send(event)` calls for the same event MUST NOT be rejected; all callers receive the relay's `OK` outcome.
  - Verbatim quote:
    > "shouldn't be rejected at all."
    *(2026-08-31 15:38 UTC, `digdig` `1220/transcript^922`)*

- **FR-017 (Lazy HTTP NIP-11 fetch, caching, and plain error)**: `Relay::nip11()` MUST fetch the document over HTTP lazily on first read without opening a WebSocket, share the cached result across observers, and surface `None` while loading, `Some(Ok(RelayDocument))` when served, or `Some(Err(..))` (including `"relay serves no NIP-11 document"` when absent) without a `"Present"` wrapper.
  - Verbatim quotes:
    > "doesn't \"observe relays\" sound like we are going to be watching for nip11 changes? nip11 is a single http call; not a stream"
    *(2026-07-13 06:36 UTC, `digdig` `16492/transcript^103`)*
    > "why fava.relay_document(relay) and not just relay.nip11() or something like that?"
    *(2026-09-10 20:02 UTC, `digdig` `794/transcript^3192`)*
    > "\"Present\" imagine calling it \"present\" ffs! Maybe \"loading\", maybe \"error\", but \"present\", just fucking show the document if it's fucking there"
    *(2026-09-10 18:52 UTC, `digdig` `794/transcript^2969`)*

- **FR-018 (NIP-11 refresh on connection open)**: Once `Relay::nip11()` has been observed, opening a connection MUST trigger a refresh fetch, updating the document on success and preserving the previously fetched document if a refresh fails.
  - Provenance: `docs/specs/relays.md` A17 (derived from 2026-07-13 `16492/transcript^9` caching/aggregation without polling).

- **FR-019 (Single-socket NIP-42 `AUTH` execution)**: `Relay` MUST handle `RelayMessage::Auth { challenge }` and `auth-required:` refusals on `CLOSED` / `OK false` on its own socket using `RelayBuilder::auth_policies(...)`, expose `Relay::authentication() -> Live<RelayAuthState>`, sign kind `22242` `ClientMessage::Auth(event)` via `fava-signer` without verifying the signed event or forwarding it to `fava-events`, park waiting REQs and sends without a send reply timeout while policy/signing run, rewrite all open REQs and waiting sends on `OK true`, end waiting work with verbatim refusal messages on decline / signing error / `OK false`, expose `Relay::account_match()` / `Relay::is_idle()` for `fava-relay-pools`, and reset all auth state and declines on transport disconnect.
  - Verbatim quotes:
    > "the authenticator shouldnt connect to any fucking relay!!!"
    *(2026-09-01 14:58 UTC, `digdig` `1220/transcript^8120`)*
    > "fava-auth sends garbage into the fucking relay connection, not a fucking NEW connection"
    *(2026-09-01 15:05 UTC, `docs/specs/authentication.md` L290)*
    > "I think it should be unattributed until someone logs in on that connection"
    *(2026-11-02 09:17 UTC, `docs/specs/authentication.md` L565; multi-`Relay` splitting owned by `fava-relay-pools`)*

- **FR-020 (App-triggered connectivity check via `Relay::check_connection` and `TransportConnection::check_liveness`)**: `TransportConnection` MUST expose `fn check_liveness(&self) {}` (default no-op), and `Relay::check_connection(&self)` MUST synchronously probe an active `Connected` transport, cancel reconnect wait and reset consecutive failures to `0` on `Retrying` or post-drop waiting relays with active demand (while preserving ordinary demand backoff unchanged), leave in-flight `Connecting` dials running with zero stale wakeups, and no-op on `Disconnected` relays without creating demand.
  - Verbatim quote:
    > "some platforms are able to know \"I just woke up\" so perhaps we can allow apps to call some kind of forced ping or something like that to check if the connections are working or to attempt right now to reconnect?"
    *(2026-12-03, `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md` A68)*

### Key Entities

- **`Relay` / `RelayBuilder`**: Cheaply cloneable handle to one single-socket relay's background runtime, configured via `Relay::builder(url, transport, input).req_debounce(...).auth_policies(...).build()`, exposing `connection()`, `check_connection()`, `authentication()`, `account_match()`, `is_idle()`, `connect_error()`, `subscriptions()`, `nip11()`, `transport()`, `request()`, and `send(event, account)`.
- **`RelayAuthState` / `RelayAccountMatch`**: Live single-socket NIP-42 state (`Unauthenticated | Requested | Authenticating(PublicKey) | Authenticated(PublicKey) | Rejected(String)`) and pool-matching outcome (`ExactAccount | Unattributed | Incompatible`).
- **`AuthenticationChallenge` / `AuthenticationDecision` / `AuthenticationPolicy` / `Decline`**: Public NIP-42 challenge (`{ relay, challenge, account }`, carrying no signer) and policy chain types in `fava-relay`.
- **`Req` / `ReqOptions`**: Retained read demand handle carrying `progress() -> Live<ReqProgress>` and `set_filters(...)`; `ReqOptions::with_account(PublicKey)` attaches optional acting account; dropping releases references and schedules `CLOSE` when the last holder drops.
- **`SendHandle`**: Retained publish demand (`Future<Output = Option<SendOutcome>>`) from `Relay::send(event, account)`, carrying `progress() -> Live<SendProgress>` and `release() -> SendReply`.
- **`RelaySubscription`**: Wire-level `REQ` snapshot (`id`, logical `filters`, `holders`, `progress`) exposed via `Relay::subscriptions()`.
- **`RelayDocument`**: Parsed NIP-11 JSON (`fields`, `self_key`).
- **`Transport` / `TransportConnection` / `TransportSession`**: Object-safe network contract with optional synchronous `on_traffic` callback (zero overhead when detached).
- **`ClientMessage` / `RelayMessage`**: Typed NIP-01 and NIP-42 wire frames (`Event`, `Req`, `Close`, `Auth` / `Event`, `Eose`, `Closed`, `Ok`, `Notice`, `Auth`) with single-pass `encode` / `decode`.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-relay` or encoded in its BDD suite:

- **Live-REQ regrouping / post-send merging across separate requests**: Explicitly rejected 2026-08-31 (`1220/transcript^1132`), 2026-09-14 (`164/transcript^1490`), and clarified 2026-11-04 (`49094/transcript^3383`). Once written, a subscription is never merged, narrowed, or replaced for another `Req`'s demand.
- **Generation numbers & rejected jargon**: `"generation"`, `"WorkEpoch"`, `"lane"`, `"atom"`, `"RelayReadPhase"`, `"RelayReadEnd"`, `"RelayDocumentState"`, `"Present"`, `"RelayReplayState"` (rejected 2026-08-19, 2026-08-31 `1220/transcript^2558`, 2026-09-04, 2026-09-10 `794/transcript^2969`).
- **Hard relay caps, bounded worker queues, or promising open REQs "SHALL NOT grow"**: Rejected 2026-08-11 ("worker queue" YAGNI), 2026-08-26 (remove boundedness), 2026-09-02 (`1220/transcript^10703`: "Don't over-validate and artificially limit shit"), 2026-09-14 (`164/transcript^1621`: `"SHALL NOT grow"` is "fucking absurd").
- **Direct event readers / fan-out on `Req` & signature verification in `fava-relay`**: Superseded/rejected 2026-09-14 (`164/transcript^3522`, `^3555`). Events flow only to `fava-events`.
- **NIP-45 `COUNT`, NIP-50 `search`, NIP-77 negentropy, `supported_nips` decisions**: Removed/deferred 2026-08-19, 2026-09-15, and 2026-10-22.
- **Relay pooling, scoring, blocklists, local-address filtering, recent-check memory, ReadRelay/WriteRelay split**: Owned elsewhere or rejected (2026-09-06, 2026-09-10, 2026-09-12, 2026-09-15, 2026-09-24).
- **Public backoff state visibility & runtime debounce mutation**: Declined 2026-08-17 ("I don't need so much visibility into backing off") and 2026-11-04 ("I don't need to change it beyond `setup!()` use").
- **Callback timeout/blocking guards**: Rejected 2026-11-02 ("IF A CALLBACK BLOCKS FOREVER THE DEV SHOULD FUCKING FIX THE CALLBACK").

---

## Open Gaps & Unbuilt Requirements *(Flagged — Not in BDD)*

These behaviors were requested or ruled by Pablo, and `crates/fava-relay/src/` does NOT satisfy them today:

1. **`cover.rs` reverse-order covering violates the 2026-12-01 ruling**:
   - *Code*: `crates/fava-relay/src/cover.rs:117-137` (and unit test `covers_a_narrower_filter_that_adds_a_constraint` at `cover.rs:397-403`) returns `Cover::All` whenever an existing/pending `{kinds:[1]}` precedes a new `{kinds:[1], authors:[a]}`, suppressing the narrower `REQ`.
   - *Ruling*: On 2026-12-01 Pablo ruled that `{kinds:[1], authors:[a]}` and `{kinds:[1]}` must not merge into one `REQ` because relay default limits on `{kinds:[1]}` can starve author `a`. Forward order (`{kinds:[1], authors:[a]}` then `{kinds:[1]}`) already stays separate (covered in `request_lifecycle.feature`); reverse order requires updating `cover::covers`.
2. **`Relay::notices()` is unbuilt**:
   - *Code*: `wire.rs` decodes `RelayMessage::Notice { message }` (`wire.rs:65-68, 223-225`), but `relay.rs:1462` hits `_ => {}` and drops every `NOTICE`; no `Relay::notices()` API exists.
   - *Ruling*: On 2026-10-07 (`5/transcript^3492`), Pablo explicitly rejected removing the `NOTICE` stream ("this is something we need to provide as a feature").
3. **~~NIP-42 `AUTH` handling & per-account connection split~~ — Closed (2026-12-02, `014-nip42-support`; simplified 2026-12-06, `021-remove-signer-propdrilling`)**:
   - *Built*: `wire.rs` encodes `ClientMessage::Auth(Event)` and decodes `RelayMessage::Auth { challenge }`; `auth.rs` + `relay.rs` implement single-socket NIP-42 `AUTH`, `RelayBuilder::auth_policies(...)`, `Relay::authentication() -> Live<RelayAuthState>`, `Relay::send(event, account)`, `ReqOptions::with_account(account)`, `auth-required:` parking/retry, and `Relay::account_match()` / `Relay::is_idle()`; `fava-relay-pools` owns per-URL multi-`Relay` selection (`FavaRelayPools::relay(url, account)`). Policies obtain signers themselves; `fava-relay` never prop-drills or retains signers outside transient signing. Covered by 8 executable BDD scenarios in `crates/fava-relay/tests/features/authentication.feature` (User Story 6 / `FR-019`).
4. **`Relay::invalid_events()` counter is unbuilt**:
   - *Code*: `EventInput::record` returns `()` and `Relay` has no `invalid_events()` live counter (`docs/specs/relays.md` A36).
   - *Ruling*: Approved and named `invalid_events()` on 2026-10-07; pending how `fava-events` reports verification failures back to `fava-relay`.
5. **Giving up on permanently offline relays & send reply timeout are unbuilt**:
   - *Code*: `relay.rs` retries connections indefinitely while held and has no 30 s reply timeout for unanswered sends (`docs/specs/relays.md` A15, A30).
   - *Ruling*: Pablo said permanently offline relays and temporary failures should not be retried forever (2026-07-29, 2026-08-18); exact cutoff duration remains unspecified.
6. **Splitting oversized REQ filters exceeding relay limits is unbuilt**:
   - *Ruling*: Tracked future `fava-relay` work (2026-10-29, `docs/specs/relays.md` L1037–1043).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors exist in `crates/fava-relay/src/` and are covered by unit/integration tests (`crates/fava-relay/tests/relay.rs`), **not** by BDD, because they were agent-chosen rather than explicitly specified by Pablo:

1. **`SendHandle::release()` and `SendReply` (`docs/specs/relays.md` A16)**: Agent implementation assumption (2026-10-14) allowing a caller to stop reconnect retries while still awaiting an `OK` on the current connection.
2. **Exact reconnect wait constants and default debounce (`docs/specs/relays.md` A4, A6)**: `RECONNECT_AFTER_DROP = 100 ms`, `failed_attempt_wait` starting at `200 ms` doubling to a `5 min` cap, and `DEFAULT_REQ_DEBOUNCE = 5 ms` are agent-chosen defaults (Pablo: "whatever is easiest", "a few millisecond debounce").
3. **Closed-only demand behavior (`relay.rs:1148-1165`)**: A `Req` whose subscription is `Closed` does not count as active reconnect demand on its own once the connection drops; it rewrites on reconnect only if another demand keeps or reopens the connection.
4. **Empty filter list `Relay::request(vec![], ...)` (`docs/specs/relays.md` A28)**: Opens an unshared subscription with no filters.
5. **Raw traffic monitoring (`Relay::transport()` / `TransportConnection::on_traffic`, 2026-11-04)**: Requested by Pablo and implemented on `TransportConnection` (with zero cost when detached); primarily tested in transport/integration tests (`crates/fava-transport-websocket` / `fava-transport-mock`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of implemented user-described functional requirements (`FR-001` through `FR-019`) are covered by passing, unskipped executable Cucumber BDD scenarios across `crates/fava-relay/tests/features/*.feature` (including `authentication.feature`, with `fail_on_skipped()` enabled), with all 4 original `request_grouping.feature` scenarios preserved intact.
- **SC-002**: 0 BDD scenarios encode excluded/superseded behaviors, unapproved agent inventions, or out-of-crate responsibilities.
- **SC-003**: All unbuilt user requirements and the `cover.rs` vs 2026-12-01 ruling conflict are explicitly documented under Open Gaps without modifying `crates/fava-relay/src/`.
- **SC-004**: `cargo test -p fava-relay --test bdd` passes 100% deterministically on a paused clock with zero skipped steps and zero forbidden terminology matches.
