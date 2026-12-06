# Feature Specification: `fava-publications`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-publications`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/publications.md` and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-publications` is the single publishing door that turns an `EventBuilder` (`EventBuilderExt`) or an existing `Event` into a durable, independently resumable publication intent, drives async signing, incremental routing, and per-relay delivery, and exposes live progress and callbacks to downstream consumers.

- **Owns**:
  - Single publishing door (`FavaPublications::publish`): admits either a finalized `Event` / `Arc<Event>` as-is (including republishing another author's signed event while retaining the publishing `session` separately) or a `EventBuilderExt` / `EventBuilder` (finalized once with the scope's session key), allocating a fresh `PublicationId` per publish with no deduplication and rejecting scopes with no delivery path (`PublishError::NoDeliveryPath`) or missing/mismatched signers for unsigned events (`PublishError::NoSigner`, `PublishError::SignerMismatch`).
  - Offline-first durability and immediate optimistic local visibility: persists the `PublicationRecord` through an app-provided `PublicationStore` before admitting; emits `EventWithRelays` via `on_event` immediately (with empty confirmed relays, even while unsigned) and projects current unanswered targets via `on_intended_relays`; post-admission store failures do not halt in-memory progress.
  - Async signing and post-restart signer binding: unsigned events retain their fixed authoring `id`, `pubkey`, and `created_at` while awaiting an async `Signer::signature`; signing completion updates the event, persists, emits via `on_event`, and starts relay sends; signing refusal surfaces as live runtime `signing_error` without mutating the durable record; restored unsigned publications report `SignError::SignerUnavailable(author)` until `bind_signer(signer)` supplies the author's signer and resumes delivery.
  - Exclusive relays vs incremental routing: an exclusive relay set is the complete destination set, ignores `on_relays`, skips routing, and sets `routing_finished = true`; otherwise `on_relays` are initial targets and destinations discovered by `FavaRouting` accumulate as they arrive (with no hardcoded router names or stored reasons), starting sends immediately without waiting for slow routes or offline relays.
  - Per-relay factual `Accepted` / `Refused` tracking via `Live<PublicationState>`: records each relay's first factual answer with its exact OK message verbatim, exposes `deliveries()` / `signature_state()` and reactive `changed()` notifications, emits confirmed relays on `on_event` only on new `Accepted`, and shrinks `on_intended_relays` as relays answer.
  - Stopping (`stop(id)`): marks `stopped = true`, persists, cancels unfinished signing, routing, and unsettled sends, emits `on_stop` when no other unfinished publication of that event remains, keeps in-memory state inspectable, and continues recording late factual answers.
  - Silent startup restoration (`open(store)`): loads saved records without replaying or interpreting deletions; `restore_events()` seeds unfinished records and current intended relays; `start_delivery(...)` resumes unfinished signing, routing, and sends while skipping already-terminal records.
- **Does NOT own**:
  - Physical storage encoding, file layout, database engines, or terminal-record retention/GC (`fava-publications-store-json`, `fava-publications-store-memory`, or app-provided `PublicationStore` adapters).
  - Event-builder DSLs, NIP-10/NIP-22 tagging, replies, reposts, or protocol-specific event constructors (`fava-event-builder`, `fava-nip51`, `fava-follows`, `fava-profile`, `fava-simple-groups`, etc.).
  - Routing algorithms, router implementations, or router diagnostics (`fava-routing`, `fava-router-outbox`, `fava-router-app`, `fava-router-fallback`).
  - Relay connection pooling, reconnection backoff, wire framing, or NIP-42 AUTH policy (`fava-relay`, `fava-relay-pools`, authentication policy).
  - Event verification, deduplication, replaceable-version selection, or NIP-09 deletion interpretation (`fava-events`, `fava-event-store`).
  - Semantic replaceable-event rebasing / concurrent list-edit conflict resolution (deferred / out of scope).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-25 00:37 | `docs/specs/publications.md` L23 (`5a26b3fa`) | `nmp` | Offline-first and optimistic publishing are core responsibilities. |
| 2026-07-28 20:23 | `digdig` `11308/transcript^39` (`e818c1a1`) | `nmp` | Default publishing uses routing; apps can also publish an exact already-signed event (even someone else's) as-is to explicit relays. |
| 2026-07-29 11:10–13:37 | `docs/specs/publications.md` L110–126 (`e818c1a1`) | `nmp` | Apps must see which relays accepted, which rejected, and why; rejections are permanent and nothing is attempted forever. |
| 2026-08-15 09:24–09:35 | `digdig` `17772/transcript^329`, `^414` (`01a004ac`) | `nmp` | Finished publications (including give-up on unreachable relays) should become terminal and be eligible for deletion; give-up for never-reachable relays scheduled as follow-up (currently a gap — see Plan `008`). |
| 2026-08-17 15:00–16:44 | `digdig` `9060/transcript^26`, `^47`, `^58` (`7a5b9745`) | `nmp` | Three app uses (fire-and-forget, "published!", live per-relay progress); show exact relay `OK` message verbatim for both `ok=true` and `ok=false`; no ack timestamp or `Sent` state. |
| 2026-08-18 20:16–21:40 | `digdig` `9060/transcript^91` (`7a5b9745`), `docs/specs/publications.md` L982 | `nmp` | Offline remote-signer + restart scenario; `created_at` fixed when written; persistence errors after admission may lose writes without fail-safety machinery; republishing an event is a fresh publish with no retry/dedup machinery. |
| 2026-08-19 21:01 | `digdig` `19589/transcript^558` (`01a0198b`) | `nmp` | One way of signing, one way of querying, one way of publishing. |
| 2026-09-03 08:44 | `digdig` `1284/transcript^2369` (`6f0b5ae4`) | `fava-old` | Favor Nostr vocabulary and avoid legacy jargon such as "receipts". |
| 2026-09-04 09:34–21:30 | `digdig` `1153/transcript^5617` (`01a066cf`), `docs/specs/publications.md` L641, L1051 | `fava-new` | Publishing writes through a storage adapter (not redb directly); signing requests are ephemeral (not persisted); no automatic replaceable rebasing out of the gate. |
| 2026-09-07 10:09–10:32 | `docs/specs/publications.md` L661–694 (`01a07702`) | `fava-new` | Empty relay set with no delivery path fails immediately; configurable `done_when` / `published` policy requested (still unimplemented separately from `is_terminal()`). |
| 2026-09-10 08:21–18:55 | `digdig` `794/transcript^402`, `^2935` (`d79e31a4`); `docs/specs/publications.md` L738 | `fava-new` | `fava-publications` names no routers and knows nothing about how many routers exist; rejected delivery keeps the relay's exact reason; reject `MaterializationState`; duplicate publishes of the same event need no dedup machinery; unsigned publications must be included. |
| 2026-09-12 09:19 | `digdig` `794/transcript^9785` (`d79e31a4`) | `fava-new` | Cancelling a publish is KISS: stop sending to new relays and drop unfulfilled demands. |
| 2026-09-15 11:27–11:43 | `digdig` `1190/transcript^140`, `^157` (`01a0a489`) | `fava-new` | No `Publications::unsigned` or separate unsigned type: an unsigned publication is an ordinary `Event` with empty `sig`, upgraded in place when signed. |
| 2026-09-18 14:10 | `docs/specs/publications.md` L890 (`01a0af10`) | `fava-new` | Publishing with no delivery path (`relays=false` or empty exclusive set) errors immediately; no "local-only" publication. |
| 2026-09-19 07:24–07:27 | `digdig` `1190/transcript^1488`, `^1492` (`01a0a489`) | `fava-new` | Every admitted publication (signed or unsigned) is always shown immediately through the ordinary event path. |
| 2026-10-01 08:47 | `docs/specs/publications.md` L1165–1176 (`01a0f28b`) | `fava-new` | Persist state advances until terminal in any way; delegate payload construction/id calculation to `fava-event-builder` and signing to `fava-signer` without cross-boundary rechecks. |
| 2026-10-07 | `digdig` `5/transcript^3760`, `^4044`, `^4051` | `fava-new` | Storage format and terminal-record retention belong to the `PublicationStore` adapter (`fava-publications-store-json`); `exclusive_relays` disables routing and overrides `on_relays`; `on_relays` is additive with routing. |
| 2026-10-10 09:31 | `docs/specs/publications.md` L1223 (`01a11608`) | `fava-new` | Reject `Body`/`Body::Unsigned` and three-case restoration taxonomy: save the event (signed or unsigned) and on restart simply resume missing signing, routing, or unsettled sends. |
| 2026-10-14 | `digdig` `2716/transcript^3157` (`01a11608`) | `fava-new` | Per-destination give-up: explicit refusal is permanent; unreachable relay gives up after 20 attempts once accepted elsewhere; post-admission save errors need no complex recovery. |
| 2026-10-21 | `digdig` `48271/transcript^3460` (`01a158aa`) | `fava-new` | `FavaPublications` rename; `fava-publications` MUST NOT replay events or interpret deletions on load. |
| 2026-10-23 | `digdig` `48267/transcript^1500` (`6f7b4939`) | `fava-new` | Published event enters cache with `relays = []`; confirmed `EventWithRelays::relays` contains only accepting (`OK=true`) relays; `fava-publications` owns intended `targets`; stopping emits `on_stop` so unconfirmed cache entries can be retracted. |
| 2026-10-24 | `digdig` `48262/transcript^7289` | `fava-new` | Approved live publication progress (`Live<PublicationState>`) for signing state, per-relay pending/accepted/refused status, and completion/cancellation. |
| 2026-10-28 | `digdig` `48802/transcript^148`, `^234`, `^250`, `^260` | `fava-new` | Unsigned publications restored after restart sit with `SignerUnavailable` until their signer is bound; republishing other people's events is supported and keeps `session` separate from event author. |
| 2026-11-05 | `digdig` `49962/transcript^262`, `^551` | `fava-new` | `publish` accepts an `EventBuilder` (or any `EventBuilderExt` converting into one) and finalizes it, as well as an existing `Event`. |
| 2026-11-09 | `digdig` `50744/transcript^287`, `^458` (`01a1bfc8`) | `fava-new` | `fava-publications` projects current intended relays (`on_intended_relays`) into the shared cache in memory as routing and answers progress, keeping confirmed provenance separate. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-publications/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Single publishing door with immediate optimistic visibility (Priority: P1)

An app publishes either an `EventBuilder` (finalized with the scope's session key) or an already-signed `Event` (including another author's event republished under the caller's session) through `FavaPublications::publish`. `fava-publications` validates the delivery path and signing capability before touching the store, persists the durable record, emits the event immediately with empty confirmed relays, and projects the target relays as intended so local reads see the event optimistically.

**Why this priority**: One publishing door with immediate optimistic local visibility and durable persistence is the foundation of offline-first publishing in `fava2`.

**Independent Test**: Open `FavaPublications` with an in-memory `PublicationStore`, attach `on_event` and `on_intended_relays` callbacks, and publish builders, already-signed events by another author, duplicate publishes, invalid scopes/signers, and store failures.

**Acceptance Scenarios** (`crates/fava-publications/tests/features/admission_and_visibility.feature`):

1. **Given** an open `FavaPublications` with event and intended-relay observers, **When** Alice publishes an `EventBuilder` of kind `1` with content `"hello offline"` to exclusive relay `wss://r1.example`, **Then** publishing succeeds with a `PublicationId`, the store persists the unsigned record authored by Alice with session Alice, `on_event` immediately emits the event with empty confirmed relays, and `on_intended_relays` projects `wss://r1.example`. *(Maps to `FR-001`, `FR-002`, `FR-004`)*
2. **Given** an open `FavaPublications` with delivery started and an already-signed event authored by Bob, **When** Alice republishes Bob's signed event to exclusive relay `wss://archive.example`, **Then** publishing succeeds without signing, the retained record keeps Bob's event id, author, and signature while recording Alice as `session`, and `wss://archive.example` receives Bob's exact signed event. *(Maps to `FR-001`, `FR-002`)*
3. **Given** an open `FavaPublications` and an already-signed event authored by Alice, **When** Alice publishes that same event twice to exclusive relay `wss://r1.example`, **Then** both calls succeed with two distinct `PublicationId`s and both records are stored independently. *(Maps to `FR-001`)*
4. **Given** an open `FavaPublications`, **When** Alice publishes a signed event with relays disabled, publishes an unsigned event with no scope signer, and publishes an unsigned event authored by Alice using Bob's signer, **Then** they fail immediately with `NoDeliveryPath`, `NoSigner`, and `SignerMismatch` respectively, nothing is saved to the store, and `on_event` emits nothing. *(Maps to `FR-003`)*
5. **Given** an open `FavaPublications` backed by a store that fails its initial save, **When** Alice publishes a signed event to `wss://r1.example`, **Then** publishing fails with `PublishError::Store` and `on_event` emits nothing; **Given** a store that succeeds on admission and fails all later saves, **When** Alice publishes and `wss://r1.example` later accepts with `"stored"`, **Then** in-memory progress records the acceptance and becomes terminal despite the later store failure. *(Maps to `FR-004`)*

---

### User Story 2 - Async signing, offline waiting, and restart recovery with `bind_signer` (Priority: P1)

When an unsigned event is published with an unreachable or slow async signer, the event stays visible locally with its fixed authoring `id` and `created_at` until the signer answers. If a signer refuses, the failure surfaces in live `PublicationState::signing_error` without altering the durable record. After restart, `FavaPublications::open(store)` loads saved records silently, `restore_events()` seeds unfinished publications and intended relays, and unsigned restored records report `SignError::SignerUnavailable` until `bind_signer` provides the author's signer and completes signing and delivery; already-terminal records are never redelivered.

**Why this priority**: Offline authoring with remote signers across app restarts is Pablo's primary end-to-end scenario for `fava-publications`.

**Independent Test**: Use controllable/refusing async `Signer` implementations, a shared `PublicationStore`, and `MockTransport` relays to verify pending signing, deferred signature completion, signer refusal, silent reopen, `restore_events()`, `bind_signer`, and skipping terminal records on restart.

**Acceptance Scenarios** (`crates/fava-publications/tests/features/signing_and_restart.feature`):

1. **Given** an open `FavaPublications` with delivery started and a deferred async signer for Alice, **When** Alice publishes a kind `1` draft created at `1000` to exclusive relay `wss://r1.example`, **Then** `on_event` immediately emits the unsigned event with `created_at = 1000` and `signature_state` is `Waiting`; **When** Alice's signer later returns a valid signature, **Then** the retained event keeps its original id and `created_at = 1000`, gains the signature, is persisted and re-emitted via `on_event`, and is delivered and accepted on `wss://r1.example`. *(Maps to `FR-005`, `FR-006`)*
2. **Given** an open `FavaPublications` with delivery started and a refusing signer for Alice that rejects with `"user declined"`, **When** Alice publishes an unsigned event to exclusive relay `wss://r1.example`, **Then** `Live<PublicationState>` reports `SignError::Signer("user declined")`, the relay is never contacted, the saved record stays unsigned and non-terminal, and reopening from the store clears the runtime `signing_error`. *(Maps to `FR-005`, `FR-006`)*
3. **Given** an unsigned publication by Alice saved in the store targeting exclusive relay `wss://r1.example` before restart, **When** `FavaPublications::open(store)` runs with callbacks attached, **Then** opening emits nothing; **When** `restore_events()` runs, **Then** `on_event` emits the unfinished unsigned event with empty relays and `on_intended_relays` projects `wss://r1.example`; **When** `start_delivery` runs without a signer, **Then** `Live<PublicationState>` reports `SignerUnavailable` for Alice; **When** `bind_signer` supplies Alice's signer, **Then** the event is signed, delivered, and accepted by `wss://r1.example`. *(Maps to `FR-006`, `FR-011`)*
4. **Given** a signed publication whose exclusive target `wss://r1.example` already accepted before restart, **When** `FavaPublications::open(store)`, `restore_events()`, and `start_delivery` run, **Then** `restore_events()` emits nothing and `wss://r1.example` receives zero connection attempts. *(Maps to `FR-011`)*

---

### User Story 3 - Incremental routing, exclusivity, and per-relay factual answers via `Live<PublicationState>` (Priority: P1)

An exclusive relay scope bypasses routers completely and ignores `on_relays`. A non-exclusive scope starts sending to `on_relays` right away and accumulates additional destinations as `FavaRouting` emits them, delivering without waiting on slow or silent relays. Each relay's first factual `Accepted` or `Refused` answer is recorded with its exact message verbatim, wakes `Live<PublicationState>` readers, updates confirmed and intended relay projections, and marks the record terminal once signed, routing has finished, and every target has answered.

**Why this priority**: Incremental router-agnostic delivery and exact per-relay `OK` status visibility are the core delivery contract apps present to users.

**Independent Test**: Wire `FavaRouting` with dynamic/counting test routers and `MockTransport` relays, plus `FavaPublications::answer(...)`, asserting target accumulation, router skipping on exclusivity, `Live::changed()`, `deliveries()`, `on_event`, `on_intended_relays`, and `is_terminal()`.

**Acceptance Scenarios** (`crates/fava-publications/tests/features/routing_and_relay_answers.feature`):

1. **Given** an open `FavaPublications` with delivery started and a counting router installed, **When** Alice publishes a signed event with `on_relays = [wss://ignored.example]` and `exclusive_relays = [wss://only.example]`, **Then** the router is never opened, `targets` contains only `wss://only.example`, `routing_finished` is immediately `true`, and `wss://only.example` accepts the event while `wss://ignored.example` receives zero connections. *(Maps to `FR-007`)*
2. **Given** an open `FavaPublications` with delivery started, a silent relay `wss://slow.example`, and an accepting relay `wss://routed.example`, **When** Alice publishes a signed event with `on_relays = [wss://slow.example]` (non-exclusive) and a router later reports `wss://routed.example` and finishes, **Then** delivery contacts `wss://slow.example` immediately, adds `wss://routed.example` when routed without being blocked by `wss://slow.example`, records `Accepted` on `wss://routed.example`, and sets `routing_finished = true`. *(Maps to `FR-007`, `FR-008`)*
3. **Given** an open `FavaPublications` and a signed publication targeting exclusive relays `wss://r1.example` and `wss://r2.example`, **When** `wss://r1.example` answers `Accepted` with `"stored ok"` and a repeat answer for `wss://r1.example` arrives as `Refused` with `"too late"`, **Then** `Live<PublicationState>` notifies readers, `wss://r1.example` keeps its first answer `"accepted: stored ok"`, `on_event` emits confirmed relays `[wss://r1.example]` once, `on_intended_relays` shrinks to `[wss://r2.example]`, and `is_terminal()` is still `false`; **When** `wss://r2.example` answers `Refused` with `"blocked: paywall"`, **Then** `deliveries()` shows `"refused: blocked: paywall"`, `on_intended_relays` becomes empty, `on_event` does not emit for the refusal, and `is_terminal()` becomes `true`. *(Maps to `FR-008`, `FR-009`)*

---

### User Story 4 - Stopping delivery cleanly without losing facts (Priority: P2)

Calling `stop(id)` marks the publication stopped, persists that terminal transition, cancels pending signing, routing, and unsettled relay sends, clears its intended relays, and fires `on_stop` when no other unfinished publication of the same event remains. The stopped publication stays inspectable through `publication(id)`, and a late factual relay answer arriving afterward is still recorded and emitted if accepted.

**Why this priority**: Users must be able to cancel queued offline publications cleanly while keeping factual history accurate if a relay still confirms an already-written event.

**Independent Test**: Call `stop(id)` on a publication awaiting a pending signer, on one of two publications sharing an event, and followed by a late factual `Accepted` answer, verifying cancellation, callbacks, projections, and retained state.

**Acceptance Scenarios** (`crates/fava-publications/tests/features/stopping.feature`):

1. **Given** an open `FavaPublications` with delivery started and a pending async signer for Alice, **When** Alice publishes an unsigned event to exclusive relay `wss://r1.example` and stops that publication, **Then** `record.stopped` and `record.is_terminal()` become `true`, `wss://r1.example` receives zero connections, `on_intended_relays` clears to empty, `on_stop` receives the event id, and `publication(id)` remains readable. *(Maps to `FR-010`)*
2. **Given** an open `FavaPublications` with two publications of the same signed event targeting `wss://r1.example` and `[wss://r1.example, wss://r2.example]` respectively, **When** the first publication is stopped, **Then** `on_stop` is not emitted and `on_intended_relays` still retains `[wss://r1.example, wss://r2.example]`; **When** the second publication is also stopped, **Then** `on_intended_relays` clears to empty and `on_stop` emits the event id. *(Maps to `FR-010`)*
3. **Given** a stopped publication targeting `wss://r1.example`, **When** a late factual `Accepted` answer with `"late ok"` arrives for `wss://r1.example`, **Then** `record.stopped` remains `true`, `record.answers` records `Accepted { message: "late ok" }`, and `on_event` emits the event with confirmed relay `wss://r1.example`. *(Maps to `FR-009`, `FR-010`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Single publishing door accepting builders or events, no dedup)**: `FavaPublications::publish` MUST accept either an `EventBuilder` / `EventBuilderExt` (finalized with the scope's session key unless authored) or an existing `Event` / `Arc<Event>` as-is (including republishing another author's signed event while retaining the caller's `session` separately), and each publish MUST allocate a distinct `PublicationId` without deduplicating repeated publishes of the same event.
  - Verbatim quotes:
    > "as another important note; we must be dilligently sure that there's one way of doing things; one way of signing, one way of querying, one way of publishing"
    *(2026-08-19 21:01 UTC, `digdig` `19589/transcript^558`)*
    > "fava.publish() is supposed to take an event builder and finalize it... and this should be based on an event builder..."
    *(2026-11-05, `digdig` `49962/transcript^262`)*
    > "I do care about republications of other people's events."
    *(2026-10-28, `digdig` `48802/transcript^260`)*
    > "if we do fava.publish(event1) and get a receipt 1 and then 5ms or 5 days later we do fava.publish(event1) and we get receipt 2, it's completely fine. Again, doesn't require ANY special machinery."
    *(2026-09-10 08:35 UTC, `docs/specs/publications.md` L738)*

- **FR-002 (Immediate optimistic visibility & separate intended-relay projection)**: Upon admission, `fava-publications` MUST immediately emit the event (signed or unsigned) through `on_event` with empty confirmed relays and project its unanswered target relays through `on_intended_relays` without mixing intended relays into confirmed `EventWithRelays::relays`.
  - Verbatim quotes:
    > "fava.publish(event_builder) -> goes into the publishing queue -- the event might be signed, might not be signed, regardless, it's literally the exact same code and the same structure and everything is the same / there is no 'pending_projection', there is no 'shiould this publication be shown' -- that's always a YES!"
    *(2026-09-19 07:25 UTC, `digdig` `1190/transcript^1492`)*
    > "on the event cache we only associate event<>relay with where it was published ('EVENT' responds with OK=true) or seen (i.e. event returned on a REQ). fava-publications keeps its own list of 'publication x is intended to go to relays x,y,z'"
    *(2026-10-23 19:57 UTC, `digdig` `48267/transcript^1500`)*
    > "I mean the obvious thing is tht we want the event cache to know that the event WILL be published to relayA while that's is still something that we want to do... sounds good; let's do it at the event store shared cache in memory"
    *(2026-11-09, `digdig` `50744/transcript^287`, `^458`)*

- **FR-003 (Fail fast on missing delivery path or invalid signer)**: `publish` MUST reject scopes with no delivery path (`PublishError::NoDeliveryPath`) and unsigned events without a matching scope signer (`PublishError::NoSigner`, `PublishError::SignerMismatch`) before touching the store or emitting events.
  - Verbatim quotes:
    > "publish with relays=false or empty on_relays and routing false should immediately error out for publication -- i.e. there's no point in saying .publish() when we have guarantee that the publication will never be sent anywhere -- there is 'local-only' publication"
    *(2026-09-18 14:10 UTC, `docs/specs/publications.md` L890)*
    > "'should publishing through a read-only session fail immediately' => yes, agreed."
    *(2026-09-07 10:22 UTC, `docs/specs/publications.md` L687)*

- **FR-004 (Adapter-owned durability & best-effort post-admission saves)**: `fava-publications` MUST persist through the app-provided `PublicationStore` adapter, failing admission if the initial save fails while allowing in-memory progress to continue if a later post-admission save fails.
  - Verbatim quotes:
    > "this should be up to the adapter that's used to persist this kind of stuff. fava-publications shouldn't know/care about what's the algorithm/storage that keeps this information."
    *(2026-10-07, `digdig` `5/transcript^3760`)*
    > "Any type of 'persistence error' is completely fine to just lose the data." / "3. I really dont care about what happens when saving publication progress... whatever is simpler/requires less code..."
    *(2026-08-18 `docs/specs/publications.md` L982; 2026-10-14 `digdig` `2716/transcript^3157`)*

- **FR-005 (Async signing preserves fixed event identity, releases signer immediately, and exposes live failures)**: Unsigned publications MUST keep their fixed `id`, `pubkey`, and `created_at` while awaiting async signing; signing completion attaches the signature, persists, drops the publication's signer immediately before relay delivery completes, re-emits via `on_event`, and starts relay delivery passing only `record.session` (`Option<PublicKey>`) to `Relay::send`; signing refusal surfaces as live runtime `signing_error` without mutating the durable record and drops the signer immediately; pre-signed events and `stop(id)` never retain signers.
  - Verbatim quotes:
    > "the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field... when a signature arrives its just sent again with the fucking signature."
    *(2026-09-15 11:43 UTC, `docs/specs/publications.md` L934; `digdig` `1190/transcript^157`)*
    > "created_at stamped on monday *is* right"
    *(2026-08-18 20:52 UTC, `docs/specs/publications.md` L324)*
    > "the app also needs to fucking know if the event is failing to be signed (i.e. a remote signer is not reachable)"
    *(2026-08-17 15:38 UTC, `docs/specs/publications.md` L203)*

- **FR-006 (Post-restart `SignerUnavailable` and `bind_signer`)**: Restored unsigned publications without a bound signer MUST remain saved and report `SignError::SignerUnavailable(author)` until `bind_signer(signer)` supplies the matching author's signer and resumes signing and delivery.
  - Verbatim quotes:
    > "we would expect publications that have a signer need on a signer that is not available to just sit there with a 'signer for x unavailable' type of error or something"
    *(2026-10-28, `digdig` `48802/transcript^148`)*
    > "after restart the app would restore the signers, and then how would publications that are waiting on a signature get the signature?"
    *(2026-10-28, `digdig` `48802/transcript^234`)*

- **FR-007 (Exclusive relays disable routing; non-exclusive scopes stream routes incrementally)**: An exclusive relay set MUST be the complete destination set, ignore `on_relays`, skip routers, and set `routing_finished = true`. Non-exclusive scopes MUST deliver to `on_relays` and router-discovered destinations as each arrives without knowing which routers exist or waiting for slow routes/relays.
  - Verbatim quotes:
    > "Make on_relays additive for reads and writes consistently, no `routing` parameter should exist, instead `exclusive_relays` means 'no routing'... for publishing on_relays is basically ignored if there's an exclusive_relays set"
    *(2026-10-07, `digdig` `5/transcript^4044`, `^4051`)*
    > "to be clear, publications doesn't name ANY router, it just says that it needs routes for the event, it doesn't know, but there could be 3 or 5 or 1 routers sending it results."
    *(2026-09-10 09:20 UTC, `digdig` `794/transcript^402`)*
    > "routers might sometimes be able to tell immediately the routing, sometimes with a lot of latency; results need to be able to be provided as they arrive without waiting for one set completion"
    *(2026-10-06, `docs/specs/publications.md` L1183)*

- **FR-008 (Live progress via `Live<PublicationState>`)**: Callers MUST be able to inspect a publication's current state and await changes through `publication(id) -> Option<Live<PublicationState>>`, covering signing state, target relays, per-relay status text (`deliveries()`), routing completion, and stopped/terminal status.
  - Verbatim quotes:
    > "show me real code examples: 1. an app publishes, doesn't care about status... 2. same but the app wants to say 'published!'... 3. same but the app wants to show 'published to x relays' where x is updating as relays respond OK=true"
    *(2026-08-17 15:00 UTC, `digdig` `9060/transcript^26`)*
    > "go ahead" *(approving live publication progress)*
    *(2026-10-24, `digdig` `48262/transcript^7289`)*

- **FR-009 (Factual per-relay `Accepted`/`Refused` with verbatim message)**: `fava-publications` MUST record each relay's first factual `Accepted` or `Refused` answer with the relay's exact message verbatim, treat refusal as permanent (never retrying), emit confirmed relays on `on_event` only for new acceptances, shrink `on_intended_relays` on answers, and mark `is_terminal()` once signed with `routing_finished` and every target answered.
  - Verbatim quotes:
    > "1. apps need to be able to show exactly what the relay responded both with ok=true and ok=false / 2. no need for ack time on when the relay answered"
    *(2026-08-17 15:52 UTC, `digdig` `9060/transcript^47`)*
    > "if the relay rejects the deliver it's not 'waiting' its not 'stopped', it's rejected... and with a reason (whatever the relay said)"
    *(2026-09-10 18:35 UTC, `digdig` `794/transcript^2935`)*

- **FR-010 (KISS stopping)**: `stop(id)` MUST mark `stopped = true`, set `is_terminal()`, persist, cancel unfinished signing, routing, and sends, update `on_intended_relays`, emit `on_stop` when no other unfinished publication of the same event remains, keep the state readable, and still accept late factual relay answers.
  - Verbatim quotes:
    > "Also, cancelling a publish should be kiss. Stop sending to new relays (ie remove whatever demands etc that are not fulfilled yet) no need to do anything fancy or special"
    *(2026-09-12 09:19 UTC, `digdig` `794/transcript^9785`)*
    > "alice publishes event 1 / immediately goes in the event cache with relays = [] ... meanwhile alice stops the publishing of event 1, fava-events tells this stoppage to the event cache: the event cache sees event 1 is on 0 relays: hard deletes it"
    *(2026-10-23 15:27 UTC, `docs/EXPLICIT_REQUIREMENTS.md` L2396)*

- **FR-011 (Silent startup load and resuming unfinished work)**: `FavaPublications::open(store)` MUST load stored records silently without replaying events or interpreting deletions; `restore_events()` seeds unfinished records and current intentions; `start_delivery(...)` resumes only unfinished signing, routing, and unsettled sends, skipping already-terminal records.
  - Verbatim quotes:
    > "no, that's not fucking up to publications to decide how deletions work ffs! IT MUST NOT FUCKING REPLAY SHIT!"
    *(2026-10-21, `digdig` `48271/transcript^3460`)*
    > "next time the app restarts it will see the unpublished event without a signature, or without the routes that were received, and it will simply resume the publication process from where it was left off (i.e. needs to get the signature, or routing, or whatever)."
    *(2026-10-10 09:31 UTC, `docs/specs/publications.md` L1227)*

### Key Entities

- **`FavaPublications`**: Cloneable handle owning durable publication records, transient in-memory signers strictly while unsigned publications await or execute signing (no account-wide signer cache), callbacks (`on_event`, `on_stop`, `on_intended_relays`), and active delivery tasks.
- **`PublicationId`**: Stable 128-bit ID allocated once per `publish`, rendered and serialized as 32 lowercase hex digits.
- **`PublicationRecord`**: Canonical durable record (`id`, `event`, `session`, `targets`, `answers`, `routing_finished`, `stopped`) persisted via `PublicationStore::save`.
- **`PublicationState`**: Live view state pairing `record: PublicationRecord` with runtime `signing_error: Option<SignError>`, exposed via `Live<PublicationState>`.
- **`RelayAnswer` & `RelayDelivery`**: Factual per-relay result (`Accepted { message }` or `Refused { message }`) and display projection (`accepted`, `refused: <msg>`, `waiting`).
- **`PublicationStore`**: Synchronous persistence boundary (`load`, `save`) implemented by external adapter crates (`fava-publications-store-json`, `fava-publications-store-memory`).

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-publications` or encoded as requirements in its BDD suite:

- **Legacy jargon ("receipts", `Body`/`Body::Unsigned`, `MaterializationState`, `RelayFact`, `WriteRelays`/`ReadRelays`, `Unknown`/`Retryable`/`Sent`)**: Explicitly rejected across 2026-08-17, 2026-09-01, 2026-09-03 (`1284/transcript^2369`), 2026-09-10 (`794/transcript^2935`), 2026-09-17, 2026-10-10, and 2026-10-22.
- **Semantic replaceable-event rebasing / delta conflict merging**: Requested 2026-08-12, killed 2026-08-19, and explicitly deferred on 2026-09-04 (`1153/transcript^5617`) and 2026-09-07 ("lossless list-edit conflicts => out of scope").
- **Event builders and protocol taggers owned by `fava-publications`**: Event construction, tagging (`tag_event`, `tag_pubkey`, `reply`), and protocol-specific builders belong in `fava-event-builder` and protocol crates, not `fava-publications` (2026-10-26/27).
- **Hardcoded router types, stored router reasons, or legacy schema decoders**: Rejected 2026-09-10 (`794/transcript^402`) and 2026-09-14 ("I don't want any legacy bullshit").
- **Embedded database/filesystem/JSON persistence (`redb`, direct files)**: Rejected 2026-09-04 ("massive coupling"), 2026-09-30, and 2026-10-07 (`5/transcript^3760`); persistence belongs to `PublicationStore` adapters.
- **Deduplication/coalescing of repeated publishes or `retry(id)` API**: Explicitly rejected 2026-08-17, 2026-08-18, and 2026-09-10 (republishing an event creates a new `PublicationId`).
- **Restoration replay or deletion interpretation inside `fava-publications`**: Explicitly rejected 2026-10-21 (`48271/transcript^3460`); `FavaPublications::query` was deleted 2026-10-23.
- **NIP-42 AUTH decisions or relay connection policies inside `fava-publications`**: Belong to `fava-relay` and the app's auth policy (2026-08-17, 2026-09-01, 2026-09-04).
- **Relay acknowledgment timestamps, persisted attempt history, or pagination**: Explicitly rejected 2026-08-17 (`9060/transcript^47`), 2026-08-19 ("completely yagni"), and 2026-09-07 ("pagination => out of scope").

---

## Flagged Gaps & Underdefined Edges *(Not in BDD yet — Tracked in Plan `008`)*

The following gaps exist between Pablo's verified requirements and current `crates/fava-publications/src/lib.rs` (tracked in [`specs/008-publications-terminal-and-durability/spec.md`](../../008-publications-terminal-and-durability/spec.md)):

1. **`is_terminal()` does not reflect 20-attempt give-up (Plan `008` Defect 1)**:
   - *Current code*: `wait_for_send` releases an unreachable relay after 20 connection attempts once another relay accepts, but records nothing on `PublicationRecord`. Consequently, `unanswered_relays()` stays non-empty, `is_terminal()` stays `false`, `JsonPublicationStore::save` never deletes `<id>.json`, restarting retries 20 more times, `RelayDelivery::status()` stays stuck at `"waiting"`, and `emit_intended()` keeps projecting the dead relay.
   - *User requirement violated*: 2026-08-15 (`17772/transcript^329`: *"once the write intent has been executed across the relays it was meant to go to (including a GaveUp because one of the relays was not reachable, etc) it should be deleted"*) and 2026-10-14 (`2716/transcript^3157`).
2. **Missing `publications()` enumeration (Plan `008` Defect 2 / `docs/specs/publications.md` A16)**:
   - *Current code*: `FavaPublications` exposes `publication(id)` and `stop(id)`, but has no `publications()` method to enumerate active or restored publications after a restart.
   - *User requirement*: 2026-07-29 & 2026-09-07 (apps must be able to inspect all events waiting to be published after reopening without tracking `PublicationId`s separately).
3. **Dead `Result<(), StoreFailure>` return types on `stop` and `answer` (Plan `008` Defect 3 / `docs/specs/publications.md` A17)**:
   - *Current code*: `FavaPublications::stop`, `FavaPublications::answer`, and internal helpers (`change`, `record_relay_answer`, `add_targets`, `apply_route`) return `Result<(), StoreFailure>` even though `change()` discards `self.store.save(...)` errors and always returns `Ok(())`.
4. **Unwind panic inside `deliver()` wedges `running` (Plan `008` Defect 4)**:
   - *Current code*: `resume()` inserts `id` into `self.running` before spawning `deliver()` without a `Drop` guard; a panic inside a custom `Router` or `Signer` leaves `id` wedged in `running`.
5. **Configurable `published()` / `done_when` policy (`docs/specs/publications.md` A13a)**:
   - *Current code*: Not implemented separately from durable `is_terminal()`. Pablo requested a configurable `done_when` defaulting to 2 relays (or 100% when 1 target) once routing finishes (2026-09-07).
6. **Agent-chosen details covered only by unit tests (not BDD)**:
   - Reentrant `Live::changed()` waker safety outside the `records` lock, `PublicationId` nanosecond+counter hex encoding (`A42`), answering for a relay outside `targets`, and `bind_signer` concurrency race recovery in `finish_delivery`.

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified implemented user-described requirements (`FR-001` through `FR-011`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-publications/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded/superseded behaviors, legacy "receipt" vocabulary, or out-of-crate responsibilities.
- **SC-003**: Every Plan `008` gap (`is_terminal()` on give-up, missing `publications()` enumeration, dead `Result<(), StoreFailure>` on `stop`/`answer`, unwind cleanup) and A13a (`done_when`) is explicitly flagged without altering `src/`.
- **SC-004**: `cargo test -p fava-publications --test bdd`, `rustfmt --edition 2024 --check crates/fava-publications/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-publications --test bdd -- -D warnings` pass cleanly with zero warnings.
