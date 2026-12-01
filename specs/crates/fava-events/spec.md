# Feature Specification: `fava-events`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-events`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus Claude/Codex session archives for mid-turn and compressed sessions, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-events` receives Nostr events (each paired with the relays that accepted or showed it) from any source, verifies relay arrivals once, reconciles event state, writes resolved changes to the event cache, and emits resolved changes to its registered callback.

- **Owns**:
  - Verify-once ingest for relay-shown events (`verify_event`): first sight of an unseen event ID checks its ID and Schnorr signature via `fava-primitives::Event::verify`; repeat arrivals from other relays compare signatures against the held signed copy instead of re-verifying; local events with no relay source (the app's own, including unsigned drafts) bypass verification.
  - Same-ID deduplication, relay unioning on `EventWithRelays`, live event sharing (`FavaEvents::event(id)`), and unsigned-to-signed upgrades.
  - Replaceable and addressable best-version selection (newer `created_at` wins), emitting `replaces` for replaced versions and `superseded: true` for older versions arriving after a newer one.
  - NIP-09 deletion interpretation (author-qualified `e` targets in either arrival order, same-author `a` coordinate cutoffs) and supplying resolved `deletes` IDs plus `mark_deleted` markers in one `EventChange` type.
  - NIP-40 expiration: dropping already-expired arrivals and scheduling automatic removal emissions when deadlines pass.
  - Nonblocking submission (`accept`, `event_callback`, `input`), ordered background processing, stopping unconfirmed publications (`stop_callback`), forwarding current intended relays (`intention_callback`), and delegating `query(filters, admitted_relays)` straight to the cache.
- **Does NOT own**:
  - Relay connections, wire frame decoding, or per-relay subscription management (`fava-relay`, `fava-relay-pools`, `fava-subscriptions`).
  - Live filtered views, active-filter indexing, or observer registration (`fava-observations`).
  - Physical persistence, write batching, SQLite schema, or skipping ephemeral writes to disk (`fava-event-store`, `fava-event-store-sqlite`).
  - Publication queues, signing, retries, or persisting intended relay lists (`fava-publications`, `fava-signer`).
  - Event counting (`count` was removed from the whole product on 2026-10-22) or NIP-50 search (removed 2026-09-15).
  - Flagging or banning misbehaving relays (left open for later on 2026-08-12) or per-relay current versions for replaceable events (explicitly deferred on 2026-11-09).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` / `origin: "human"` / Codex `response_item` user turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-07-12 14:55 | `digdig` `10871/transcript^5` (`d39dcb3c`) | `nmp` | All events from relays MUST be validated on the way in so forged events never reach anything, for any kind. |
| 2026-07-29 11:10 | `digdig` `11308/transcript^93` (`e818c1a1`) | `nmp` | Apps must be able to see which relays each event came from. |
| 2026-08-12 18:11 | `digdig` `17628/transcript^8` (`019ff728`) | `nmp` | First sight from relay A validates signature before storing or delivering; repeat from relay B skips Schnorr and checks signature equality. (Flagging bad relays left open for later.) |
| 2026-08-17 15:15–15:47 | `digdig` `6937/transcript^47`, `^54`, `^65` (`1a41c8d1`) | `nmp` | Signature verification MUST happen only once at ingest; DB events are never re-validated on read; on known ID, compare signatures and skip on mismatch. |
| 2026-08-18 21:06 | `digdig` `9060/transcript^95` (`7a5b9745`) | `nmp` | Deleting a post marks it deleted immediately and notifies live queries to remove it. |
| 2026-08-19 19:10 | `digdig` `19589/transcript^409` (`01a0198b`) | `nmp` / `fava-old` | Kind `5` deletion is author-qualified (`pubkey1` cannot delete `pubkey2`'s event) and marks targets deleted so they cannot be resurrected; replaced events are dropped (narrowed for `ids` filters 2026-10-16/23). |
| 2026-09-11 13:38–15:42 | `digdig` `794/transcript^8273`, `^8427` (`d79e31a4`) | `fava-new` | Expiry is automatic, not an external caller's job; ephemeral events are never written to the cache. (Multiplexing moved to `fava-observations` 2026-10-17.) |
| 2026-09-14 14:03–18:29 | `digdig` `164/transcript^2207`, `^2525`, `^2926`, `^3522` (`97395c6d`) | `fava-new` | `fava-relay` MUST NOT verify signatures; `fava-events` selects best replaceable version; `accept` returns no duplicate/refused status; removed unused `query`/`count` (query restored 2026-10-17/23). |
| 2026-09-15 11:27–11:43 | `digdig` `1190/transcript^140`, `^157` (`01a0a489`) | `fava-new` | Pre-signature publications are ordinary `Event` values with empty `sig` accepted via `accept()`; when signed, re-accepting upgrades and delivers them. |
| 2026-10-10 09:31–14:32 | `digdig` `2716/transcript^1221`, `^1746`, `^1760` (`01a11608`) | `fava-new` | Avoid `VerifiedEvent` naming (future per-relay sampling); never check our own signer's signature; reject `Body`/`Origin`/`imported`/`claims`. (Edge-only placement superseded 2026-10-26 when verification moved back to `fava-events`.) |
| 2026-10-16 08:50 | Codex `01a14395` L309 | `fava-new` | An `ids:[1]` observer keeps older version `1` even when a newer version replaces it on broad filters. |
| 2026-10-17 11:26–12:43 | `digdig` `48277/transcript^306`, `^370` (`01a14395`) | `fava-new` | Split responsibilities: `fava-events` owns dedup, replacement, deletion, expiry and sends resolved changes to `fava-observations`. (Sync input superseded 2026-10-21.) |
| 2026-10-18 15:13 | `digdig` `2716/transcript^8565` (`01a11608`) | `fava-new` | `fava-events` owns no views; it emits that an event expired and downstream consumers update views. |
| 2026-10-19 05:55–06:38 | `digdig` `48272/transcript^138` (`01a152b5`); Codex `01a14f98` L293, L350 | `fava-new` | Nonblocking ingestion; store Alice's deletion even when it names Bob's event, delete only Alice's in both arrival orders; cache does not re-apply deletion logic; submit arrivals without pre-reading relay history. |
| 2026-10-20 09:35–10:47 | `digdig` `48262/transcript^18`, `^492` (`01a152e2`) | `fava-new` | Core responsibilities summary (replaceable best-version, deduping, relay hydration, deletion and expiration); canonical term is "replaced". |
| 2026-10-21 09:14–10:31 | `digdig` `48271/transcript^2588`, `^3494` (`01a158aa`); `48262/transcript^1200` | `fava-new` | Rename `Events` → `FavaEvents`; authorize nonblocking worker and replacing `EventFacts`; unpublished deletions affect queries even when the query does not ask for kind `5`. |
| 2026-10-22 09:00–09:18 | `digdig` `48268/transcript^9`, `^394`; `48262/transcript^3460` | `fava-new` | Obliterate "event body" and "relay facts"; `EventWithRelays` holds `event` + relays without observation timestamps. |
| 2026-10-23 09:09–19:57 | `digdig` `48266/transcript^1165`; `48267/transcript^249`, `^640`, `^1231`, `^1500`; Claude `6f7b4939` side-convo L66, L70, L79, L121, L134, L162 | `fava-new` | Author-qualified deletion BDD stories; resolved `EventChange { event, superseded, replaces, deletes }`; `one type, fold it` (`CacheWrite` folded into `EventChange`); `FavaEvents::query` trusts cache directly; `fava.event(id)` weak-interned live copy; stopping an unconfirmed (0-relay) publication hard-deletes it while a later relay confirmation brings it back; `EventWithRelays::relays` holds only confirmed (`OK=true`) or seen (`REQ`) relays. |
| 2026-10-26 08:08 | Claude archive `bba0338f` subagent L114 (`origin: human`) | `fava-new` | **Supersedes 2026-10-10 edge placement**: `fava-events` checks signatures via a modular internal `verify_event` ("check each unseen event once"). |
| 2026-10-28 13:23–13:46 | `digdig` `48858/transcript^452`, `^488`, `^512` | `fava-new` | Backfill limit (default 500, explicit limit wins) and expiry filtering belong in the cache; expired events are not returned and are deleted. |
| 2026-11-01 14:09–17:03 | `digdig` `48912/transcript^432`, `^446`, `^579`, `^620` (`467915fe`) | `fava-new` | **Refines 2026-09-14 known-ID check**: when an event ID is already known, load the held event from cache instead of trusting the incoming payload, and compare signatures. |
| 2026-11-02 09:34 | `digdig` `48909/transcript^2327` | `fava-new` | Post-processing continuation (`on_event_seen` runs after `fava-events` has processed/verified the arrival). |
| 2026-11-09 08:18–11:12 | `digdig` `50739/transcript^428`, `^805`; `50744/transcript^287`, `^458` (`01a1bfc8`) | `fava-new` | Defer per-relay replaceable versions (`latest created_at wins` globally for now); track intended relays separately in the shared cache in memory so relay-restricted reads admit optimistic publications without altering confirmed provenance. |
| 2026-11-25 12:23 | `digdig` `50905/transcript^493` (`01a21265`) | `fava-new` | `fava-events` supplies resolved deletion markers (`EventChange.mark_deleted`) to the cache and unmarks them on eligible stop. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-events/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Verify relay events once at ingest and compare signatures on repeats (Priority: P1)

When an event arrives from a relay for the first time, `fava-events` verifies its ID and Schnorr signature before storing or emitting it so forged events never enter the system. When another relay later sends the same event ID, `fava-events` compares its signature against the already-verified held copy: matching signatures reuse the held event and record the new relay, while mismatched signatures are skipped. Local events with no relay source (including unsigned drafts) enter without verification and upgrade when a signed copy arrives.

**Why this priority**: Verify-once ingest is Pablo's foundational security and performance contract across NMP and fava2: forged relay data must never enter the cache or observers, and Schnorr verification must never repeat for known events or local drafts.

**Independent Test**: Submit forged relay events (bad signature, bad ID), valid relay events, second-relay copies with matching and mismatching signatures, and local unsigned drafts followed by signed arrivals through `FavaEvents::accept`, asserting emitted `EventChange`s and `FavaEvents::query` results.

**Acceptance Scenarios** (`crates/fava-events/tests/features/ingest_verification.feature`):

1. **Given** `fava-events` is running, **When** relay A sends an event with an invalid signature, an event with a mismatched ID, and a valid event, **Then** neither forged event is emitted or stored, and the valid event is emitted and queryable. *(Maps to `FR-001`)*
2. **Given** relay A has delivered a valid signed event, **When** relay B sends the same event ID carrying the same signature (even with altered payload text), **Then** `fava-events` reuses the held verified event, emits it with relay B, and querying that ID returns the original content with both relay A and relay B. *(Maps to `FR-002`, `FR-003`)*
3. **Given** relay A has delivered a valid signed event, **When** relay B sends the same event ID with a different signature, **Then** `fava-events` skips relay B's copy, emits nothing for it, and does not credit relay B on the stored event. *(Maps to `FR-002`)*
4. **Given** `fava-events` is running, **When** an unsigned local event with no relay source arrives and its signed copy later arrives from relay A, **Then** the unsigned local event is emitted and queryable immediately, and the later signed arrival upgrades the stored and live event with its signature and relay A. *(Maps to `FR-001`, `FR-004`)*

---

### User Story 2 - Deduplicate same-ID arrivals, merge relays in `EventWithRelays`, share live copies, and undo stopped publications (Priority: P1)

`fava-events` tracks which relays accepted or showed each event in `EventWithRelays`, shares one live `Arc<Event>` across delivery, queries, and `event(id)` lookups, forwards temporary intended-relay updates without polluting confirmed provenance, and removes an unconfirmed (zero-relay) publication when stopped while keeping confirmed events intact.

**Why this priority**: Every consumer relies on `EventWithRelays` to know where an event was seen, on shared live copies to avoid duplicating memory across observers, and on clean retraction of stopped local publications.

**Independent Test**: Feed the same event from multiple relays, assert pointer equality across delivery, `query`, and `event(id)`, exercise `intention_callback`, and exercise `stop_callback` before and after relay confirmation.

**Acceptance Scenarios** (`crates/fava-events/tests/features/relay_merging_and_live_copies.feature`):

1. **Given** `fava-events` is running, **When** the same valid event arrives from relay A and then from relay B, **Then** querying returns one `EventWithRelays` listing both relay A and relay B, and delivery, query, and `event(id)` all share the exact same live event instance. *(Maps to `FR-003`, `FR-005`)*
2. **Given** an unconfirmed local event with no relays has been accepted, **When** its publication is stopped, **Then** `fava-events` emits a removal for it and queries no longer return it; **When** relay A later confirms the same event, **Then** it is emitted and queryable with relay A, and stopping it now leaves it stored with no removal emitted. *(Maps to `FR-006`)*
3. **Given** an unconfirmed local event with no relays has been accepted, **When** its intended relays are updated to relay A, **Then** a relay-A-restricted query returns the event while its `EventWithRelays::relays` remains empty until relay A actually confirms or shows it. *(Maps to `FR-003`, `FR-012`)*

---

### User Story 3 - Select newest replaceable and addressable versions while preserving older versions for exact-ID queries (Priority: P1)

For replaceable (`0`, `3`, `10000..20000`) and addressable (`30000..40000`) coordinates, `fava-events` picks the newest `created_at` version as current, reports `replaces: [previous_id]` when a newer version supersedes the current one, marks late older arrivals with `superseded: true`, and keeps older versions queryable by exact `ids` filters while broad queries return only the current version.

**Why this priority**: Replaceable and addressable best-version selection with resolved `replaces` and `superseded` flags is a core `fava-events` responsibility so downstream observers never re-implement version ranking.

**Independent Test**: Submit newer and older versions of kind `0` and kind `30000` events in both arrival orders and across distinct `d` tags, checking `EventChange.replaces`, `EventChange.superseded`, broad queries, and exact-ID queries.

**Acceptance Scenarios** (`crates/fava-events/tests/features/replaceable_ordering.feature`):

1. **Given** Alice's kind `0` event at `t=10` has been accepted, **When** Alice's kind `0` event at `t=20` arrives, **Then** `fava-events` emits the `t=20` event with `replaces` naming the `t=10` event and `superseded` false, a broad kind `0` query returns only the `t=20` event, and an exact-ID query for the `t=10` event still returns it. *(Maps to `FR-007`)*
2. **Given** Alice's addressable kind `30000` (`d = "reading"`) event at `t=20` has been accepted, **When** an older version for the same coordinate at `t=10` arrives, **Then** `fava-events` emits the `t=10` event with `superseded` true and empty `replaces`, a broad kind `30000` query returns only the `t=20` event, and an exact-ID query for the `t=10` event returns it. *(Maps to `FR-007`)*
3. **Given** `fava-events` is running, **When** Alice's addressable kind `30000` events with `d = "one"` and `d = "two"` arrive, **Then** neither replaces the other and a broad kind `30000` query returns both. *(Maps to `FR-007`)*

---

### User Story 4 - Enforce NIP-09 deletion authorship, arrival-order independence, and coordinate cutoffs with resolved markers (Priority: P1)

`fava-events` interprets kind `5` deletion events, verifies authorship so an author can only delete their own events, stores the deletion event itself even when it names another author's event, resolves affected IDs into `EventChange.deletes`, and supplies explicit `EventChange.mark_deleted` markers so late-arriving deleted events and coordinate versions at or before the cutoff are suppressed without storage re-parsing kind `5` tags.

**Why this priority**: Author-qualified deletion in both arrival orders was the first BDD behavior Pablo explicitly wrote out for `fava-events`, and explicit resolved deletion markers were confirmed on 2026-11-25.

**Independent Test**: Submit Alice's and Bob's events and Alice's kind `5` deletions targeting both `e` IDs and `a` coordinates in both arrival orders, asserting emitted changes, `deletes`, `mark_deleted`, and query results.

**Acceptance Scenarios** (`crates/fava-events/tests/features/deletion_authorship.feature` & `crates/fava-events/tests/features/deletion_markers.feature`):

1. **Given** event 1 belongs to Alice and event 2 belongs to Bob, and Alice's deletion naming both events has been processed, **When** event 1 and event 2 arrive, **Then** event 2 is emitted and processing event 1 produces no output. *(Existing in `deletion_authorship.feature`; maps to `FR-008`)*
2. **Given** event 1 belongs to Alice and event 2 belongs to Bob, **When** event 1 and event 2 arrive and then Alice's deletion naming both events arrives, **Then** both initial events are emitted, followed by a removal for event 1 and no removal for event 2. *(Existing in `deletion_authorship.feature`; maps to `FR-008`)*
3. **Given** event 1 belongs to Alice and event 2 belongs to Bob, **When** both arrive and Alice's deletion naming both arrives, **Then** Alice's deletion event itself is stored and queryable, `mark_deleted` carries Alice-qualified ID markers, event 1 is excluded from queries, and event 2 remains queryable. *(Maps to `FR-008`, `FR-009`)*
4. **Given** Alice's kind `0` event at `t=10` has been accepted, **When** Alice's kind `5` coordinate deletion at `t=20` arrives, **Then** `fava-events` emits a removal for the `t=10` event and a coordinate cutoff marker at `t=20`; **When** Alice's kind `0` at `t=15` and then at `t=25` arrive, **Then** `t=15` produces no output and `t=25` is emitted and queryable. *(Maps to `FR-009`)*
5. **Given** Alice's kind `0` event at `t=30` has been accepted, **When** Alice's older kind `5` coordinate deletion at `t=20` arrives, **Then** `fava-events` emits no removal for the `t=30` event and it remains queryable. *(Maps to `FR-009`)*

---

### User Story 5 - Drop expired NIP-40 arrivals and remove events automatically when their expiration arrives (Priority: P2)

`fava-events` drops events whose NIP-40 `expiration` timestamp has already passed on arrival, schedules deadlines automatically for unexpired events without external polling or manual expiry calls, and emits a removal change (`event: None`, `deletes: [id]`) when a deadline passes.

**Why this priority**: Automatic expiration prevents stale timed events from lingering in caches or live views without requiring callers to trigger expiry sweeps.

**Independent Test**: Submit an event with a past expiration tag and verify silence and empty query; submit an event expiring in ~1 second and verify it is emitted first and then automatically retracted once its deadline passes.

**Acceptance Scenarios** (`crates/fava-events/tests/features/nip40_expiration.feature`):

1. **Given** `fava-events` is running, **When** an already-expired event arrives, **Then** it produces no change output and is absent from queries. *(Maps to `FR-010`)*
2. **Given** `fava-events` is running, **When** an active event with an imminent NIP-40 expiration arrives, **Then** it is emitted immediately and, once its expiration deadline passes without further input, `fava-events` emits a removal for it and removes it from queries. *(Maps to `FR-010`)*

---

### User Story 6 - Nonblocking submission and post-processing continuation (Priority: P2)

Submitting an event via `accept` (or `event_callback`) returns immediately without waiting for cache work or callback delivery, while the background worker processes arrivals in order and runs any `EventInput::record` continuation after `on_change` with `Some(event)` when accepted or `None` when rejected, deleted, or expired.

**Why this priority**: Producers (`fava-relay`, `fava-publications`) must never stall behind cache or observer work, while relay callbacks such as `on_event_seen` need to know when an arrival has been verified and handled.

**Independent Test**: Block a controlled `EventCache` collaborator on `latest`, submit an event via `accept`, verify `accept` returns before the gate opens, then release the gate and verify delivery; submit valid and forged events via `input().record` with continuations and assert `Some(event)` after `on_change` vs `None`.

**Acceptance Scenarios** (`crates/fava-events/tests/features/nonblocking_submission.feature`):

1. **Given** cache processing is blocked by a controlled gate, **When** an event is submitted through `accept`, **Then** `accept` returns before the gate is released, and releasing the gate emits the event. *(Maps to `FR-011`)*
2. **Given** `fava-events` is running, **When** a valid event and a forged relay event are submitted through `input().record` with continuations, **Then** the valid event's continuation receives the verified event after `on_change` has emitted it, and the forged event's continuation receives nothing while `on_change` stays silent. *(Maps to `FR-011`)*

---

### Edge Cases

- **Already-deleted arrival**: An event whose ID or coordinate cutoff is already marked deleted produces no `EventChange`, is not written to the cache, and passes `None` to any `EventContinuation`.
- **Unpublished deletion affecting queries that omit kind `5`**: Because an unpublished local kind `5` enters `fava-events` directly with `relays = []`, its resolved `deletes` and `mark_deleted` are written to the cache immediately, so a subsequent `query` for kind `1` excludes the deleted note even though the filter does not ask for kind `5` (`48271/transcript^3494`).
- **Ephemeral events**: `fava-events` processes ephemeral events through the same ordinary arrival path as any other kind; skipping disk storage belongs solely to the event cache (`48528/transcript^63`).
- **Cross-author coordinate deletion**: A kind `5` event containing an `a` tag whose pubkey differs from the deletion event's author is ignored for deletion (`deletion_targets` filters to `coordinate.public_key == event.pubkey`).

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Verify-once ingest for relay arrivals; local events unchecked)**: `fava-events` MUST verify the ID and Schnorr signature of every unseen relay-shown event before storing or emitting it, via a modular internal verification boundary (`verify_event`), and MUST NOT verify local events that have no relay source (including unsigned drafts and locally signed events).
  - Verbatim quotes:
    > `"forged kind 10002" -- we already addressed that; all events MUST be validated on the way in from the relays so "forged" should NEVER reach anything, not on 10002 or on ANY event kind.`
    *(2026-07-12 14:55 UTC, `digdig` `10871/transcript^5`, `nmp`)*
    > `whatever the fuck 1782 or anything else says: sig verification MUST ONLY HAPPNE ONCE! ONLY AT EVENT INGEST -- THAT'S IT`
    *(2026-08-17 15:15 UTC, `digdig` `6937/transcript^47`, `nmp`)*
    > `no, our own signer's signature shouldn't be checked!`
    *(2026-10-10 09:31 UTC, `digdig` `2716/transcript^1221`, `fava-new`)*
    > `yes, fava-events checks signatures; let's make sure the validation is done in a very modular way as I will want to be able to make the "how to check" algorithm more sophisticated. For now the algorithm is just "check each unseen event once". From the point of view of fava-events' accept() it should just call some internal module with verify_event(event, relay) or something like that`
    > `so > fava-events' accept() -> fava-events' verify_event(event, source) -> fava-primitives' Event::verify`
    *(2026-10-26 08:08 UTC, Claude archive `bba0338f` subagent L114 `origin: human`, `fava-new`)*

- **FR-002 (Signature comparison and held-event substitution on known IDs)**: When a relay sends an event whose ID already has a held signed copy (in memory or in the cache), `fava-events` MUST load the held copy and compare signatures instead of running Schnorr again: if the signatures match, it MUST continue with the held event plus the arriving relay (ignoring the arriving payload); if the signature differs or is missing, it MUST skip the arrival without crediting the relay or emitting a change.
  - Verbatim quotes:
    > `when relayB sends us event 1 after we have already verified event 1's signature (because relayA already sent it or because it was already in our database somehow) we skip signature verification but we byte-for-byte check that the signature is what we expect.`
    *(2026-08-12 18:11 UTC, `digdig` `17628/transcript^8`, `nmp`)*
    > `1. then just compare the signatures, if equal then that relay sent a good event, if not equal skip it`
    *(2026-08-17 15:47 UTC, `digdig` `6937/transcript^65`, `nmp`)*
    > `definitely when we check the event cache for "do you have event id x" it should load the actual event instead of dropping it`
    *(2026-11-01 16:21 UTC, `digdig` `48912/transcript^446`, `fava-new`)*
    > `"Signature comparison" => we can just compare the string of the validated event, right?`
    > `i.e. first time we see an event id we validate it's sig, second time we see the same event id we compare that the string matches`
    *(2026-11-01 16:57 UTC, `digdig` `48912/transcript^579`, confirmed `^620`: "obviously compare the fucking signature that's what I fucking said (MANY TIMES!)", `fava-new`)*

- **FR-003 (Relay unioning and `EventWithRelays` provenance)**: `fava-events` MUST pair each event with the set of relays that accepted it (`OK=true`) or showed it (`REQ`) in `EventWithRelays { event, relays }`, deduplicating same-ID arrivals across relays so queries report every relay that confirmed or showed that event, without observation timestamps or intended relays inside `EventWithRelays::relays`.
  - Verbatim quotes:
    > `ideally the app is able to peek into what events came from what relays ... any REQ needs to be able to explain from which relays we receie different things`
    *(2026-07-29 11:10 UTC, `digdig` `11308/transcript^93`, `nmp`)*
    > `fava-events receives incoming events from different sources and reconciles the internal state of events that will flow through the system. It's reponsible for:`
    > `* replaceable event best-version`
    > `* deduping`
    > `* hydrating relays where each event was seen and when`
    > `* deletiong and expiration`
    *(2026-10-20 09:35 UTC, `digdig` `48262/transcript^18`, `fava-new`)*
    > `EventRecord having "content" as the property that holds the fucking event... also insanely stupid; how on earth is that not just called "event"???`
    > `EventWithRelay { event: FavaEvent, relay, seen_at: timestamp }`
    *(2026-10-22 09:18 UTC, `digdig` `48268/transcript^394`, `fava-new`; `seen_at` dropped 2026-10-23)*
    > `we should not persist the "inteded for relay x" on the cache; on the event cache we only associate event<>relay with where it was published ("EVENT" responds with OK=true) or seen (i.e. event returned on a REQ).`
    *(2026-10-23 19:57 UTC, `digdig` `48267/transcript^1500`, `fava-new`)*

- **FR-004 (Unsigned local events accepted and upgraded when signed)**: An unsigned local event (`sig: None`, no relays) MUST enter `fava-events` as an ordinary `Event` and be emitted and queryable; when a signed copy of the same ID arrives later, `fava-events` MUST deliver the signed event and upgrade the live copy so subsequent reads see the signature.
  - Verbatim quotes:
    > `the pre-signature value MUST be called Event -- it's fucking literally a fucking event, it just has an empty sig field ... When a signature fucking arrives and the signed event is .accept(signedEvent) again, it would just be fucking delivered to the fucking observers that are interesetd in something that matches its fucking filter!!! in the exact same fucking way that a repleaceable event arrives and observers receive "this is a better version", when a signature arrives its just sent again with the fucking signature.`
    *(2026-09-15 11:43 UTC, `digdig` `1190/transcript^157`, `fava-new`)*

- **FR-005 (Shared live event interning and direct cache query)**: `fava-events` MUST share one live `Arc<Event>` per event ID across delivery, `query`, and `FavaEvents::event(id)` lookups via a weak reference map, and `FavaEvents::query(filters, admitted_relays)` MUST delegate directly to the cache without re-running replacement, deletion, or signature validation.
  - Verbatim quotes:
    > `the consumer would directly manage retrieving the event object directly with something like fava.event(<event-id>) which would retrieve the object via fava-events and thus fava-events is able to know all the events that are currently in memory anywhere`
    > `sounds good about the alternative you propose for fava.event() lookup.`
    *(2026-10-23 11:46 & 12:00 UTC, Claude `6f7b4939` side-convo L70 & L79 `origin: human`, `fava-new`)*
    > `I said a million times I didn't want crates to "distrust" what another crate gave them and doing all these fucking "rechecks", "revalidations"....!!!`
    > `the cache is expected to send only the latest known event ... so both replacement selction and the stupid unnecessary re-check should be able to be killed, right?`
    *(2026-10-23 12:58 & 15:15 UTC, Claude `6f7b4939` side-convo L121 & L134 `origin: human`, `fava-new`)*

- **FR-006 (Undoing stopped unconfirmed publications)**: When a publication is stopped via `stop_callback()`, if no relay has accepted or shown the event (`relays` is empty), `fava-events` MUST remove it from the cache and emit `deletes: [id]`; if any relay has already accepted or shown it, `fava-events` MUST keep it; if a relay later confirms a previously stopped event, it MUST enter and be emitted as a normal arrival.
  - Verbatim quotes:
    > `alice publishes event 1`
    > `immediately goes in the event cache with relays = [] -> this is what makes event 1 show up on the observations that match it`
    > `the event starts being published to relay 1`
    > `meanwhile alice stops the publishing of event 1, fava-events tells this stoppage to the event cache: the event cache sees event 1 is on 0 relays: hard deletes it -> observers are notified to remove event 1`
    > `relay 1 confirms that it was published; fava-events is told "event 1 was seen on relay 1" -> fava-events tells observers and the event cache about the incoming event, as normal, it shows up in observers that match its fitler; event cache adds event 1 to the cache and associate it with relay1.`
    *(2026-10-23 15:27 UTC, Claude `6f7b4939` side-convo L162 `origin: human`, `fava-new`)*

- **FR-007 (Replaceable and addressable best-version selection with `replaces` and `superseded`)**: For replaceable and addressable coordinates, `fava-events` MUST select the newest `created_at` as the current version, emit `replaces: [previous_id]` when a newer version replaces the current one, emit `superseded: true` when an older version arrives after a newer one, return only the current version to broad queries, and keep older versions queryable by exact `ids` filters.
  - Verbatim quotes:
    > `the one thing we want to make sure is that if the observer used a specific filter like ids:[1] because it WANTS the event id 1 then, even though event id 1 is older it would not be replaced in the observer.`
    *(2026-10-16 08:50 UTC, Codex `01a14395` L309, `fava-new`)*
    > `fava-events receives events and sends the events to fava-observations, if that event replaces an event it adds the replaces: [ "event1" ], if it deletes it it adds deletes: [ "event1" ].`
    > `yes, the superseded: true would be necessary so that querying via ids filter would work when querying for something that's older; yeah, good addition; observations that don't use ids filter should ignore those messages then`
    *(2026-10-23 10:35 & 11:46 UTC, Claude `6f7b4939` side-convo L66 & L70 `origin: human`, `fava-new`)*
    > `latest created_at wins; which is what fava-events serves us anyway, right?`
    *(2026-11-09 08:33 UTC, `digdig` `50739/transcript^805`, `fava-new`)*

- **FR-008 (Author-qualified NIP-09 `e` deletion in both arrival orders)**: A kind `5` deletion event MUST be stored even when it names another author's event, MUST delete or suppress only target events authored by the deletion's author regardless of whether the deletion arrives before or after the targets, and MUST leave other authors' events untouched.
  - Verbatim quotes:
    > `when we ingest a kind:5 (or when we publish one from the app itself), the ingestion of the kind:5 that deletes events (assuming they are deleted by the same owner, i.e. pubkey1 can’t delete pubkey2’s event), the kind:5 event is ingested and the deleted event is marked as deleted (such that the same event is not refetched and resucitated later)`
    *(2026-08-19 19:10 UTC, `digdig` `19589/transcript^409`, `nmp` / `fava-old`)*
    > `if alice deletes bob's event then we want to store alice's event deletion but we don't delete bob's event.`
    *(2026-10-19 05:55 UTC, `digdig` `48272/transcript^138`, `fava-new`)*
    > `ok, let's make the BDD scenario "Deletion respects authorship in both arrival orders"`
    > `alice deletes event 1 and event 2`
    > `event 1 (alice's) arrives in fava-events => nothing is emitted (since event 1 is deleted)`
    > `event 2 (bob's) arrives in fava-events => emitted since alice can't delete bob's event`
    > `and the opposite order?`
    > `event 1 and 2 arrive, both are emitted`
    > `alice deletes event 1 and event 2`
    > `event 1 is emitted as deleted`
    *(2026-10-23 09:09 UTC, `digdig` `48266/transcript^1165`, `fava-new`)*

- **FR-009 (Resolved coordinate deletions and explicit `mark_deleted` markers in one `EventChange` type)**: `fava-events` MUST own all deletion and coordinate-cutoff interpretation and emit one folded `EventChange` carrying resolved `deletes` IDs and `mark_deleted` markers for storage, deleting a coordinate's current version only when the same-author deletion's `created_at` is not older than it and suppressing late arrivals at or before that cutoff while admitting newer versions.
  - Verbatim quotes:
    > `the event cache is told "mark event id x" deleted (i.e. the event cache doesn't re-apply deletion logic based on an incoming deletion event; it's told "event x is now deleted")`
    *(2026-10-19 06:36 UTC, Codex `01a14f98` L293, `fava-new`)*
    > `fava-observations shouldn't look/care about a created_at coordinate and deletions, that's something fava-events should own completely`
    > `if fava-events says "delete coordinate x" is because it knows that coordinate x is currently event id xxx and it already checked that the deletion event is newer than the event id xxx.`
    *(2026-10-23 11:46 & 12:00 UTC, Claude `6f7b4939` side-convo L70 & L79 `origin: human`, `fava-new`)*
    > `one type, fold it`
    *(2026-10-23 19:41 UTC, `digdig` `48267/transcript^1231`, `fava-new`)*
    > `ok, implement the plan using whatever speckkit command is needed`
    *(2026-11-25 12:23 UTC, `digdig` `50905/transcript^493`, `fava-new`, authorizing `specs/003-fava-event-deletion-markers/plan.md`)*

- **FR-010 (Automatic NIP-40 expiration)**: `fava-events` MUST drop already-expired events on arrival without storing or emitting them, schedule expiration deadlines automatically for active events without external polling, and emit an expiry removal change (`event: None`, `deletes: [id]`) to the cache and callback when a deadline passes.
  - Verbatim quotes:
    > `Expire shouldn’t be something an outside caller calls; the store should apply expiring events`
    *(2026-09-11 13:38 UTC, `digdig` `794/transcript^8273`, `fava-new`)*
    > `"takes a record out of every view." => fava-events doesn't have views! or at least it shouldn't! it just says "this event is expired" or shit like that; the views are something that someone else compputes!`
    *(2026-10-18 15:13 UTC, `digdig` `2716/transcript^8565`, `fava-new`)*
    > `event cache should not return expired events (the cache could be told when an event has expired fairly simply and just delete it, couldn't it?)`
    *(2026-10-28 13:46 UTC, `digdig` `48858/transcript^512`, `fava-new`)*

- **FR-011 (Nonblocking submission and post-processing continuation)**: Submitting an event via `accept`, `event_callback`, or `input().record` MUST return without blocking on cache I/O or change-callback execution; the background worker MUST process arrivals in order and invoke any `EventContinuation` after `on_change` with `Some(Arc<Event>)` when valid and kept/held or `None` when rejected, deleted, or expired.
  - Verbatim quotes:
    > `1. fava-events receives an event, it starts processing it but doesn't block its caller (i.e. fava-relays or fava-publications continue executing)`
    *(2026-10-19 06:36 UTC, Codex `01a14f98` L293, `fava-new`)*
    > `go ahead, both nonblock fava-events worker and replacing event facts`
    *(2026-10-21 10:31 UTC, `digdig` `48262/transcript^1200`, `fava-new`)*
    > `I mean, if on_event_seen won't be called until fava-events has processed the event anyway (i.e. we've verified it) we can call the on_event_seen afterwards`
    *(2026-11-02 09:34 UTC, `digdig` `48909/transcript^2327`, `fava-new`)*

- **FR-012 (In-memory intended-relay forwarding separate from confirmed relays)**: `fava-events` MUST forward current intended-relay updates via `intention_callback()` in order with arrivals and stops to the shared cache in memory so relay-restricted reads admit optimistic publications, while keeping `EventWithRelays::relays` strictly for relays that accepted or showed the event.
  - Verbatim quotes:
    > `I mean the obvious thing is tht we want the event cache to know that the event WILL be published to relayA while that's is still something that we want to do. I.e. the event cache would need to mark in some way similar to how we associate 'event id x was seen on relay x' but that means 'event id x will be sent to relay x' ? something like that.`
    > `sounds good; let's do it at the event store shared cache in memory`
    *(2026-11-09 11:05 & 11:12 UTC, `digdig` `50744/transcript^287`, `^458`, `fava-new`)*

### Key Entities

- **`FavaEvents`**: Cheaply cloneable owner handle sharing one `Arc<dyn EventCache>`, one background processing worker, one `OnceLock<EventChangeCallback>`, and one weak-reference event interner.
- **`EventWithRelays`** (`fava-event-model`): Pairs `event: Arc<Event>` with `relays: BTreeSet<RelayUrl>`, listing only relays that accepted (`OK=true`) or showed (`REQ`) the event.
- **`EventChange`** (`fava-event-model`): The single folded change payload delivered to both `EventCache::write` and `on_change`, carrying `event`, `intended_relays`, `intended_relays_changed`, `superseded`, `replaces`, `deletes`, and `mark_deleted`.
- **`DeletionTarget`** (`fava-event-model`): Author-qualified `Id { id, author }` or same-author `Coordinate { coordinate, before }` marker produced by `fava-events` for storage.
- **`EventInput`** (`fava-event-model`): Paired `record` (`EventRecorder` with optional `EventContinuation`) and `settled` (`EventSettledCallback`) handles sharing the `fava-events` worker.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-events` or encoded in its BDD suite:

- **Obsolete vocabulary & wrapper types (`VerifiedEvent`, `EventRecord`, `Body`, `RelayFact`, `EventFacts`, `CacheWrite`, `Origin`, `Source`, `imported`, `claims`, `"sightings"`)**: Explicitly rejected or folded on 2026-10-10 (`2716/transcript^1221`), 2026-10-12 (`2716/transcript^2028`), 2026-10-19 (Codex `01a14f98` L293), 2026-10-22 (`48268/transcript^9`, `^394`), and 2026-10-23 (`48267/transcript^1231`).
- **Runtime source registration (`add_source`, `AttachedIndex`)**: Rejected 2026-10-16 (`docs/EXPLICIT_REQUIREMENTS.md` L1636–1648) and removed.
- **Event counting (`FavaEvents::count`) and NIP-50 `search`**: `count` was ordered deleted from the entire product on 2026-10-22 (`docs/EXPLICIT_REQUIREMENTS.md` L63–69); NIP-50 `search` was removed 2026-09-15 (`docs/specs/events.md` L551).
- **Observation ownership, filter matching, or relay fan-out inside `fava-events`**: Split to `fava-observations` on 2026-10-17 (`48277/transcript^306`, `^370`); relay-level direct event consumers were banned on 2026-09-14 (`164/transcript^3522`).
- **Re-validating events coming out of the cache or verifying our own signer's signature**: Explicitly prohibited on 2026-08-17 (`6937/transcript^54`), 2026-10-10 (`2716/transcript^1221`), and 2026-10-23 (Claude `6f7b4939` side-convo L121).
- **Flagging or banning relays that send invalid signatures**: Left open as a future idea on 2026-08-12 (`17628/transcript^8`); `fava-events` has no relay-banning or `invalid_events` reporting surface today.
- **Relay-specific current versions for replaceable events**: Explicitly deferred on 2026-11-09 (`50739/transcript^428`, `^805`); global `latest created_at wins` applies for now.
- **Worker batching for SQLite or observation chunking, and a second event LRU in front of the cache**: Rejected as adapter/consumer justification on 2026-10-19 (`docs/specs/events.md` L760–778) and declined after measurement on 2026-11 (`docs/specs/events.md` A55–A56).
- **Separate ephemeral `Occurrences` API or `Clock` injection**: Ephemeral events use the ordinary `accept` path (`48528/transcript^63`; `docs/specs/events.md` A36); `Clock`/`SystemClock`/`ManualClock` were deleted on 2026-10-19 (`48528/transcript^63`).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following behaviors currently exist in `crates/fava-events/src/lib.rs` and `src/verify.rs` and are covered by unit tests, **not** by BDD, because they were chosen or extrapolated by agents rather than explicitly specified by Pablo:

1. **Equal-`created_at` tie-breaking (`docs/specs/events.md` A5)**:
   - *Current code*: `EventRank::newer_than` breaks equal `created_at` ties by preferring the lexicographically lower `EventId` (standard NIP-01).
   - *Provenance*: Pablo stated `latest created_at wins` / `higher created_at` without specifying the tie-breaker; the lower-ID tie-breaker is NIP-01 / A5.
2. **Coordinate (`a`-tag) deletion inspects only the current version (`docs/specs/events.md` A47)**:
   - *Current code*: When a kind `5` carries an `a` tag, `fava-events` checks only `cache.latest(coordinate)` and emits `deletes: [current.id]` if `current.created_at <= deletion.created_at`, without scanning historical superseded versions (while the cutoff still blocks future arrivals at or before `deletion.created_at`).
   - *Provenance*: Simplified departure from full NIP-09 history scanning adopted under Pablo's 2026-10-23 "whatever is easiest/most-straightforward" (`6f7b4939` side-convo L83).
3. **Stopped current coordinate version restores the previous unexpired stored version, and stopped deletion clears shared markers (`docs/specs/events.md` A49, A60)**:
   - *Current code*: Stopping an unconfirmed current coordinate version scans `cache.versions` for the newest remaining unexpired version newer than `deleted_before` and emits it alongside `deletes: [stopped_id]`. Stopping an unconfirmed deletion removes its `mark_deleted` targets (clearing a coordinate cutoff only on exact timestamp match), accepting a missed deletion if two deletions shared one marker.
   - *Provenance*: Agent-designed detail extending Pablo's 2026-10-23 stop flow (`6f7b4939` side-convo L162) and 2026-11-25 marker plan (`50905/transcript^493`).
4. **Evicted deletion targets absent from both interner and cache (`docs/specs/events.md` A47, A50)**:
   - *Current code*: An `e` target is looked up in the interner then the cache; if neither holds it, it is added to `mark_deleted` only and omitted from `deletes`.
   - *Provenance*: Accepted corner case (`48267/transcript^640`: *"the 'the cache evicted' scenario is a corner case that's not worth it unless we prove it's a problem"*).
5. **Expiry scheduling offset (`expiration + 1s`) and expired arrivals having no causal effect (`lib.rs` L475; `docs/specs/events.md` A51)**:
   - *Current code*: Deadlines are scheduled at `expiration.as_secs().saturating_add(1)` because `expired(event, now)` checks `expiration < now`. Already-expired arrivals are dropped completely (neither written nor applying replacement/deletion).
   - *Provenance*: Agent implementation choices (A51 explicitly notes dropping expired arrivals' causal effects was an agent decision).
6. **Interner weak-map sweep threshold (`Interner::SWEEP_FLOOR = 1024`) and `EventInput::settled` barrier (`lib.rs` L40, L138; `docs/specs/events.md` A53)**:
   - *Current code*: Dead weak entries are swept when the map doubles past `1024`; `input().settled` queues an ordering barrier on the worker for relay EOSE alignment.
   - *Provenance*: Internal memory-management and relay-ordering mechanisms chosen by agents.
7. **Open future directions noted by Pablo**:
   - Per-relay signature sampling policy inside `verify_event` (mentioned as a future goal on 2026-10-10 `2716/transcript^1221` and 2026-10-26 `bba0338f`, not requested now).
   - Relay misbehavior reporting / `invalid_events` counter (`17628/transcript^8`; `docs/specs/events.md` A52).
   - Preserving per-relay current versions for replaceable events (`50739/transcript^216`, deferred at `^428`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-012`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-events/tests/features/*.feature` (`fail_on_skipped()` enabled), preserving both existing scenarios in `deletion_authorship.feature`.
- **SC-002**: 0 BDD scenarios encode agent-invented requirements, unit-test-only internals, or out-of-crate responsibilities.
- **SC-003**: `fava-events` retains zero dependencies on `fava-relay`, `fava-observations`, `fava-subscriptions`, `fava-publications`, or `fava-signer`, and does not leak downstream consumer vocabulary.
- **SC-004**: `cargo test -p fava-events --test bdd` passes cleanly with zero skipped steps and zero occurrences of forbidden terminology across spec and test files.

## Assumptions

- `fava-events` always operates with one required `Arc<dyn EventCache>` supplied at construction (`FavaEvents::new(cache)`), per Pablo's 2026-09-14 ruling (`a store is required`).
- Agent-chosen defaults and edge-case implementation details are enumerated separately in **Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*** above and intentionally excluded from the BDD feature files.
