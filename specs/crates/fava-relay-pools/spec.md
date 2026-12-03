# Feature Specification: `fava-relay-pools`

**Feature Branch**: `bdd-crate-specs-and-scenarios`

**Created**: 2026-12-01

**Status**: Draft

**Input**: User-authored requirements for `fava-relay-pools`, recovered exclusively from verified `author: "person"` turns in Pablo's coding-agent sessions (`digdig` across `fava-new`, `fava-old`, and `nmp`, plus `docs/specs/relays.md`, `docs/specs/authentication.md`, and `docs/EXPLICIT_REQUIREMENTS.md`). No agent proposals, assumptions, or unapproved safety checks are treated as user requirements.

## Crate Responsibilities & Boundaries

`fava-relay-pools` is the shared per-URL relay pool that creates, selects, and reuses single-socket `fava_relay::Relay` handles across `fava`, `fava-subscriptions`, `fava-publications`, and app inspection views.

- **Owns**:
  - Per-URL pooling of single-socket `fava_relay::Relay` handles keyed by canonical `fava_primitives::RelayUrl` (`FavaRelayPools::relay(url, account: Option<PublicKey>) -> Relay`; clones of `FavaRelayPools` share one pool). Unauthenticated work across any number of accounts shares one `Relay` (one socket) per URL; once a `Relay` is attributed to an account, `ExactAccount` lookups reuse it while other accounts' (or anonymous) lookups reuse an `Unattributed` `Relay` or spawn a new unauthenticated `Relay` for that URL. Redundant `Connection::Disconnected` + `Relay::is_idle()` extra `Relay`s are pruned on lookup while always retaining at least one `Relay` per known URL.
  - Setup-time pool configuration (`FavaRelayPools::builder(transport)` with `.req_debounce(Duration)` completed by `.build(EventInput)`).
  - Live pool introspection of pooled relays (`FavaRelayPools::relays() -> Live<Arc<[Relay]>>`, ordered by `(url, creation_order)`) and live pool-wide open wire requests (`FavaRelayPools::open_requests() -> Live<usize>`, summing `Relay::subscriptions().len()` across all pooled relays), without creating relays or connection demand when read.
- **Does NOT own**:
  - Per-relay single-socket transport I/O, reconnection, `REQ` sharing/folding, `EVENT` sends, `NOTICE` streaming, NIP-42 `AUTH` state/protocol (`Relay::authentication()`, `Relay::account_match()`, `Relay::is_idle()`), or NIP-11 document fetching (`fava-relay` and `fava-transport-websocket` own those; NIP-11 belongs to each `Relay`, never the pool).
  - Global relay caps, local/private address filtering, relay blocklist gates, relay scoring/ranking, or recent-check history (explicitly excluded or deferred by Pablo).
  - Routing decisions (`fava-routing` and individual routers own which relays to query or publish to).

### Chronological Rulings & Quote Provenance

All quotes below were verified directly against `author: "person"` turns:

| Date (UTC) | Source Ref | Workspace | Ruling Summary |
|---|---|---|---|
| 2026-05-27 07:45 | `digdig` `14382/transcript^5`, `^104` | `nmp` | Asked to disconnect relays when unused for a while (distinguishing temporary connections from logged-in/app relays in NMP; in `fava2` each `Relay` disconnects immediately when its last demand drops). |
| 2026-08-11 18:07 | `digdig` `17539/transcript^4554` (`019ff043-f015-7fc3-a279-7a78f67a3c6e`) | `nmp` | Floating a NIP-51 relay blacklist gate at connection time — explicitly deferred ("food for thought, not something we need to address right away"). |
| 2026-08-12 15:00 | Codex `019ff067-4650-7720-9526-4a9bb2c3e9b7` (`docs/specs/relays.md` L81–85) | `nmp` | Relays are plain relay URLs; canonicalizing and deduplicating belong in lower layers, not repeated in every caller. |
| 2026-09-02 05:12 | Claude Code `034e23e7-a971-407d-9e19-00326637f8f9` (`docs/specs/relays.md` L377–381) | `fava-old` | Rejected artificial bounds/caps ("Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always"). |
| 2026-09-03 21:22 | `digdig` `1153/transcript^543` (`01a066cf-9f98-747f-ae32-3cbf0abe7980`) | `fava-new` | Asked what owns the policy for creating connections and disconnecting unused relays. |
| 2026-09-09 12:30 | `digdig` `986/transcript^405` (`01a084f9-a50f-7081-bf8f-e82609065468`) | `fava-new` | Directionally described connection demand: modules express need for a relay, connection opens when demanded and closes when no demand remains ("not to be taken literally"). |
| 2026-09-09 21:09 | `digdig` `986/transcript^1387` (`01a084f9-a50f-7081-bf8f-e82609065468`) | `fava-new` | Asked to decouple `fava-relay` and `fava-relay-pools`, following NDK's `NDKRelay` / `NDKRelayPool` split. |
| 2026-09-10 11:10–11:26 | `digdig` `1184/transcript^74`, `794/transcript^995` | `fava-new` | Floated relay scoring/ranking in `fava-relay-pools` ("just spitballing here"), then settled the same day: "ranking relays, something for the future, to keep track of, not to do now at all". |
| 2026-09-10 20:09–20:11 | `digdig` `794/transcript^3273`, `986/transcript^7882`, `^7892` | `fava-new` | Insisted `fava-relay-pools` exist as its own crate separate from `fava-relay`. |
| 2026-09-15 13:23 | `digdig` `1189/transcript^591` (`01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`) | `fava-new` | Rejected deleting `fava-relay-pools` or moving `RelayPool` into `fava-relay`: "relay pool should be a separate concern... `fava-relay::RelayPool` shouldn't exist." |
| 2026-09-15 14:40 | `digdig` `1189/transcript^787` (`01a0a459-62a9-73e9-b1f0-ef5d0d30cc12`) | `fava-new` | Rejected pool-owned NIP-11: "why would nip-11 be something relaypool owns? its obviously something about an individual relay, not a relaypool". |
| 2026-09-24 08:17 | Claude Code `7ec41cf4-7041-455e-a0e3-c30728765bf5` (`docs/specs/relays.md` L905) | `fava-new` | No local-address filtering: "I don't want to filter out 127.0.0.1 relays -- at least not now". |
| 2026-10-23 10:01 | `digdig` `48262/transcript^6251` | `fava-new` | Directed extracting the relay registry out of `fava` into `fava-relay-pools` starting from its consumer README contract. |
| 2026-10-28 | `digdig` `48790/transcript^222`, `48789/transcript^1249` | `fava-new` | Requested pool state inspection ("see the state of the relay pool and inspect that kind of stuff") and originally approved making `RelayMap` public ("ok, I guess it sounds simple enough"); superseded by `Live<Arc<[Relay]>>` on 2026-12-02 when per-URL multi-`Relay` pooling replaced 1:1 `RelayMap`. |
| 2026-11-02 09:08–09:41 | `digdig` `48995/transcript^94`, `^118`, `^241` (`58f13296-a5d0-471a-b537-0b93a8c45981`) | `fava-new` | **Supersedes 2026-09-18 eager per-`(URL, account)` key**: relays stay unattributed until authenticated; when a socket authenticates in place as one account, other accounts' new work opens a fresh unattributed socket (`FavaRelayPools` pools single-socket `Relay`s per canonical `RelayUrl`). |
| 2026-11-02 & 2026-11-06 | `digdig` `49079/transcript^342`, `^492` | `fava-new` | Wanted to peek total connections, total subscriptions (both wire REQs and app subscriptions depending on context), and total known relays ("only relays fava created a connection for", not cached relay lists). |
| 2026-11-03 18:29–18:59 | `digdig` `49112/transcript^1571`, `^1695`, `^1741`, `^1750` | `fava-new` | Wanted pool status breakdown by relay connection state (`Connected`, `Connecting`, `Retrying`, `Disconnected` — explicitly choosing `Disconnected` over `Idle`). |
| 2026-11-04 14:22–15:34 | `digdig` `50706/transcript^11`, `^247`, `^1108`, `^1158`, `^1237` | `fava-new` | Configured subscription merge delay (`req_debounce`) once at setup via `FavaRelayPools::builder(transport)` passed into `Fava`, rejecting a runtime setter ("KISS"). |
| 2026-11-06 11:10 | `digdig` `50733/transcript^11`, `^100` | `fava-new` | Disliked `fava.relays().relays()`; approved `fava.pool().relay(url)` / `fava.pool().relays()`. |
| 2026-12-03 | `docs/EXPLICIT_REQUIREMENTS.md` (`fava-relay and fava-relay-pools`) | `fava-new` | Added lock-free `FavaRelayPools::check_connections(&self)` fanning out `Relay::check_connection()` across all pooled relays without creating relays or demand. |

---

## User Scenarios & Testing *(mandatory)*

Only behaviors explicitly described by Pablo are encoded in the executable BDD suite (`crates/fava-relay-pools/tests/features/*.feature`). Every acceptance scenario below maps 1-to-1 to a Cucumber scenario.

### User Story 1 - Shared relay identity, canonical URL reuse, unauthenticated multi-account sharing, and setup-time pool configuration (Priority: P1)

Callers look up relays in `FavaRelayPools` using canonical `RelayUrl` values and an optional acting account (`relay(url, account)`) across cloned pool handles, share one unauthenticated single-socket `fava_relay::Relay` per canonical URL across any number of accounts with no global cap or local-address filtering, and have setup-time `req_debounce` configuration applied to every relay the pool creates.

**Why this priority**: Shared per-URL relay pooling and setup-time pool configuration are the core reason `fava-relay-pools` exists as a separate crate from `fava-relay` and `fava`.

**Independent Test**: Build a `FavaRelayPools` over `MockTransport`, look up canonical-equivalent URLs, multiple unauthenticated accounts + anonymous, distinct URLs, local URLs, and distinct pools, and verify shared vs distinct `Relay` identities and `req_debounce` behavior on created relays.

**Acceptance Scenarios** (`crates/fava-relay-pools/tests/features/relay_identity_and_reuse.feature`):

1. **Given** a relay pool, **When** a caller looks up `"wss://relay.example"`, looks up `"wss://relay.example/"`, and a clone of the pool looks up `"wss://RELAY.EXAMPLE/"`, **Then** all three lookups return the same relay handle and the pool holds 1 known relay. *(Maps to `FR-001`)*
2. **Given** a relay pool, **When** five accounts (`alice`, `bob`, `charlie`, `dave`, `eve`) and anonymous (`None`) look up `"wss://relay.example"` while unauthenticated, **Then** all six lookups return the same `Relay` handle (`1` known relay, `1` transport connect attempt and `1` open session when requests open), and after requests drop to `Disconnected` the same `Relay` is retained and reused on subsequent lookup. *(Maps to `FR-001`)*
3. **Given** a relay pool and a second independent relay pool, **When** the first pool looks up `"wss://a.example"` and `"wss://b.example"`, and the second pool looks up `"wss://a.example"`, **Then** `"wss://a.example"` and `"wss://b.example"` in the first pool are distinct relay handles and `"wss://a.example"` in the second pool is distinct from `"wss://a.example"` in the first pool. *(Maps to `FR-001`)*
4. **Given** a relay pool configured with a `req_debounce` of `60` seconds and a second relay pool configured with a `req_debounce` of `0` milliseconds, **When** each pool looks up `"wss://relay.example"`, connects, and opens a kind `1` request, **Then** after `25` milliseconds the `60`-second pool has written `0` `REQ` messages to the transport while the `0`-millisecond pool has written `1` `REQ` message. *(Maps to `FR-003`)*
5. **Given** a relay pool, **When** a caller looks up `"ws://127.0.0.1:7777"`, `"ws://localhost:8080"`, and `25` distinct `"wss://"` relays, **Then** every local and remote relay is created without filtering or capping and the pool holds `27` known relays. *(Maps to `FR-006`)*

---

### User Story 2 - Lazy connection on demand, multi-socket account splits, idle extra pruning, and identity reuse across idle periods (Priority: P1)

Looking up a relay in `FavaRelayPools` does not connect by itself; a connection opens only when a caller holds demand on that `Relay`, drops back to `Disconnected` when all demand is released, splits new work for other accounts onto a second concurrent unauthenticated `Relay` only when an existing `Relay` becomes attributed to an account in place, prunes redundant `Disconnected` + `is_idle()` extra `Relay`s on lookup while retaining at least one `Relay` per known URL across idle periods, and lets caller-held relays outlive a dropped pool handle.

**Why this priority**: Demand-driven connection lifecycle, in-place attribution splits, and redundant idle extra pruning are the boundary contract between `fava-relay-pools` (multi-`Relay` pooling) and `fava-relay` (single-socket connection demand and auth state).

**Independent Test**: Look up relays in a pool, assert zero transport connects before demand, open and drop connection demand, drop caller handles and re-look up via a pool clone, drop the pool while holding a `Relay` and its connection, transition a `Relay` to `Authenticated(bob)` while Alice holds a `REQ` and verify concurrent two-socket operation + `open_requests()`, and drop requests to verify redundant idle extra pruning keeps ≥ 1 `Relay` per URL.

**Acceptance Scenarios** (`crates/fava-relay-pools/tests/features/idle_lifecycle.feature`):

1. **Given** a relay pool, **When** a caller looks up `"wss://relay.example"`, **Then** that relay's connection state is `Disconnected` and the transport has `0` connect attempts for `"wss://relay.example"`; **When** the caller opens a kind `1` request on `"wss://relay.example"`, **Then** its connection state becomes `Connected` with `1` connect attempt; **When** that request is dropped, **Then** its connection state returns to `Disconnected`. *(Maps to `FR-002`)*
2. **Given** a relay pool where a caller looked up `"wss://relay.example"` and dropped their relay handle, **When** a clone of the pool later looks up `"wss://relay.example/"`, **Then** `"wss://relay.example"` remained in `relays()` as `Disconnected` and the later lookup returns the same relay handle. *(Maps to `FR-002`)*
3. **Given** a relay pool where a caller holds `"wss://relay.example"` and an active kind `1` request on it, **When** the pool handle is dropped, **Then** the held relay remains `Connected`; **When** the caller drops the request, **Then** the held relay transitions to `Disconnected`. *(Maps to `FR-002`)*
4. **Given** a silent relay pool with an active kind `1` request for Alice on `Relay` #1 (`"wss://relay.example"`), **When** `Relay` #1 transitions to `Authenticated(bob)`, **Then** Bob's lookup reuses `Relay` #1 (`1` known relay, Alice's request stays `Active`), Alice's next lookup spawns a new `Unauthenticated` `Relay` #2 (`2` known relays), Charlie and anonymous lookups reuse `Relay` #2, and opening a request on `Relay` #2 runs `2` concurrent open sessions on `"wss://relay.example"` with `open_requests() == 2`. *(Maps to `FR-001`, `FR-004`, `FR-005`)*
5. **Given** a relay pool with `Relay` #1 (`Authenticated(bob)`) and `Relay` #2 (`Unauthenticated`) both connected on `"wss://relay.example"`, **When** `Relay` #2's request drops so `Relay` #2 becomes `Disconnected` and idle and Bob looks up `"wss://relay.example"`, **Then** `Relay` #2 is pruned leaving `1` known relay (`Relay` #1); **When** `Relay` #1 later disconnects and resets to `Unauthenticated`, **Then** `Relay` #1 stays retained (`≥ 1` per known URL) and is reused on subsequent lookup. *(Maps to `FR-002`, `FR-004`)*

---

### User Story 3 - Live pool introspection of pooled relays, connection states, and open requests without creating demand (Priority: P2)

An app or status bar observes `FavaRelayPools::relays()` (`Live<Arc<[Relay]>>`, ordered by `(url, creation_order)`) and `FavaRelayPools::open_requests()` (`Live<usize>`) live to see every single-socket `Relay` currently pooled, each relay's `Connection` and `RelayAuthState`, and the total open wire `REQ`s across all pooled relays (including split sockets for the same URL and relays created after observation started), without reads creating relays or opening connections.

**Why this priority**: Pablo explicitly asked to inspect pool state, per-relay connection states (`Connected`, `Connecting`, `Retrying`, `Disconnected`), known relay counts, and open wire subscriptions across the pool.

**Independent Test**: Subscribe to `pools.relays()` and `pools.open_requests()` on a fresh pool, verify passive reads create no relays/connections and repeat lookups do not republish `relays()`, inspect mixed `Connected`/`Retrying`/`Disconnected` states across pooled relays, and verify `open_requests()` rises across all pooled relays and drops back to `0` when requests drop.

**Acceptance Scenarios** (`crates/fava-relay-pools/tests/features/pool_introspection.feature`):

1. **Given** a fresh relay pool with a live `relays()` observer, **When** `"wss://a.example"` is looked up for the first time, **Then** `relays()` publishes an update containing `"wss://a.example"`; **When** `"wss://a.example/"` is looked up again and `relays()` is read again, **Then** the `relays()` revision does not advance and the transport still has `0` connect attempts for `"wss://a.example"`. *(Maps to `FR-004`)*
2. **Given** a relay pool where `"wss://offline.example"` is offline, **When** a caller opens a request on `"wss://online.example"`, opens a request on `"wss://offline.example"`, and looks up `"wss://idle.example"` without opening a request, **Then** inspecting `relays()` reports `3` known relays with `"wss://online.example"` `Connected`, `"wss://offline.example"` `Retrying`, and `"wss://idle.example"` `Disconnected`. *(Maps to `FR-004`)*
3. **Given** a fresh silent relay pool with a live `open_requests()` observer, **Then** `open_requests()` starts at `0` with `0` transport connect attempts; **When** callers open `2` ungrouped requests on `"wss://a.example"` and `1` ungrouped request on `"wss://b.example"`, **Then** `open_requests()` reports `3`; **When** all `3` requests are dropped, **Then** `open_requests()` returns to `0`. *(Maps to `FR-005`)*
4. **Given** a silent relay pool holding two concurrent `Connected` sockets for `"wss://online.example"` and one `Disconnected` `"wss://idle.example"`, **When** `check_connections()` is called on the pool, **Then** both `Connected` sockets receive a liveness check while `"wss://idle.example"` has `0` connect attempts and the pool creates no new relays. *(Maps to `FR-007`)*

---

## Requirements *(mandatory)*

### Functional Requirements (Verified User-Described Behaviors)

- **FR-001 (Separate pool crate with per-URL multi-`Relay` pooling and account-aware selection)**: `fava-relay-pools` MUST exist as a dedicated crate separate from `fava-relay` and `fava`, storing single-socket `fava_relay::Relay` instances per canonical `RelayUrl` (`by_url: BTreeMap<RelayUrl, Vec<Relay>>`) and exposing `FavaRelayPools::relay(url, account: Option<PublicKey>) -> Relay`. Selection MUST prefer the first `RelayAccountMatch::ExactAccount` match (when `account` is `Some`), then the first `RelayAccountMatch::Unattributed` match, and create a new unauthenticated `Relay` only when neither exists (delegating attribution matching to `Relay::account_match(account)`). Unauthenticated work across any number of accounts and canonical-equivalent URLs (including across cloned `FavaRelayPools` handles) MUST share one `Relay` (one socket) per URL; distinct URLs or distinct pools MUST produce distinct handles.
  - Verbatim quotes:
    > "shouldn't we decouple fava-relay (connection, subscription tracking and mgmt) and fava-relay-pools where demands/queries for relay connections can be placed? NDK does this, there's an NDKRelay and NDKRelayPool and connectivity is one part of NDKRelay and relay subscriptions another part"
    *(2026-09-09 21:09 UTC, `digdig` `986/transcript^1387`, `docs/specs/relays.md` L541–542)*
    > "\"delete fava-relay-pools\" -- why? relay pool should be a separate concern, send a sonnet agent to look at how NDK separates NDKRelay and NDKPool to separate the concerns -- fava-relay::RelayPool shouldn't exist."
    *(2026-09-15 13:23 UTC, `digdig` `1189/transcript^591`, `docs/specs/relays.md` L871)*
    > "Refusing emptiness, canonicalizing & deduping should belong in lower layers (i.e. it doesn't make sense to canonicalize and dedup both at the nmp.groups() and at the nmp.publish() and everywhere else that takes an array of relays; it belongs in a lower level primitive where REQing and EVENTing converge)."
    *(2026-08-12 15:00 UTC, Codex `019ff067-4650-7720-9526-4a9bb2c3e9b7`, `docs/specs/relays.md` L82)*
    > "complete work of removing relay registry inside fava. Start by propsing a README.md for that crate per $write-readme"
    *(2026-10-23 10:01 UTC, `digdig` `48262/transcript^6251`, `docs/specs/relays.md` L1018)*
    > "why would A imply one new socket to each relay per npub? wouldn't 5 read-only accounts use the same relay connection if they are all unauthenticated?"
    > "I think this is wrong; I think it should be unattributed until someone logs in on that connection"
    *(2026-11-02 09:08 & 09:17 UTC, `digdig` `48995/transcript^94`, `^118`, `docs/specs/authentication.md` L559, L565)*

- **FR-002 (Lazy connection on demand, idle disconnect when unreferenced, redundant idle extra pruning keeping ≥ 1 per known URL)**: Looking up a relay via `FavaRelayPools::relay(url, account)` MUST NOT open a connection by itself; a connection opens only when a caller holds demand on the returned `Relay` and transitions back to `Connection::Disconnected` when all demand drops. On lookup, `FavaRelayPools` MUST prune redundant extra `Relay` instances for that URL that are `Connection::Disconnected` and `Relay::is_idle()` while always retaining at least one `Relay` per known URL across idle periods so later lookups reuse its identity, and caller-held relays and active work MUST be able to outlive a dropped `FavaRelayPools`.
  - Verbatim quotes:
    > "shouldn't modules or crates or whatever just say \"I want to publish to relay A\" that means there's a demand for a connection to relay A, whenever it's satisfied the publishing happens as a side effect of that relay being connected. When the publishing is done or abandoned for some reason (e.g. the user cancels the publishing) the demand for that connection is removed."
    *(2026-09-09 12:30 UTC, `digdig` `986/transcript^405`, `docs/specs/relays.md` L462)*
    > "what causes the creation/eviction of a new connection to a relay? for example if we connect to relay2.com because outbox router said that we needed to publish in that relay to satisfy a publication p-tagging someone that uses relay2.com, what owns a policy of \"these are our current connections, we need to connect to this new relay, we need to disconnect from this unused relay, etc."
    *(2026-09-03 21:22 UTC, `digdig` `1153/transcript^543`, `docs/specs/relays.md` L433)*
    > "so it means \"disconnected\"?" -> "yes"
    *(2026-11-03 18:59 UTC, `digdig` `49112/transcript^1741`, `^1750`, `docs/specs/relays.md` L1013–1014)*

- **FR-003 (Setup-time pool configuration via builder, including `req_debounce`)**: `FavaRelayPools::builder(transport)` MUST accept setup-time configuration — specifically `.req_debounce(Duration)` — before `.build(EventInput)`, apply that configured debounce duration to every `Relay` created by the pool (defaulting to `fava_relay::DEFAULT_REQ_DEBOUNCE`), and expose no runtime mutation setter.
  - Verbatim quotes:
    > "I want to make it possible to change the configuration of how to merge subscriptions, right now it uses 5ms; I want it to be possible to change that to any value so that I can experiment with it on the repl manually (like changing it to any large number so I can play with it)"
    *(2026-11-04 14:22 UTC, `digdig` `50706/transcript^11`, `docs/specs/relays.md` L1100)*
    > "this setting could just be provided at fava builder or something; I don't need to change it beyond setup!() use -- whatever is simplest; I don't need anything complex -- KISS"
    *(2026-11-04, `digdig` `50706/transcript^247`, `docs/specs/relays.md` L1104)*
    > "does the fava builder instantiate a fava relay pools? could we, instead of saying fava builder \"build the relay pool with this req debounce time\" tell the fava builder \"here, use this fava relay pool\""
    *(2026-11-04 15:34 UTC, `digdig` `50706/transcript^1158`)*

- **FR-004 (Live pool introspection of pooled relays and their connection/auth states without creating demand)**: `FavaRelayPools::relays()` MUST return a `Live<Arc<[Relay]>>` ordered by `(url, creation_order)`, listing every single-socket `Relay` currently held by the pool (superseding 1:1 `RelayMap`), updating when `FavaRelayPools::relay` creates a `Relay` or prunes redundant disconnected idle extras, not republishing on repeat lookups or passive reads, always retaining at least one `Relay` per known URL after caller handles drop, and creating no relays or connections when read.
  - Verbatim quotes:
    > "we also need a way to see the state of the relay pool and inspect that kind of stuff"
    *(2026-10-28, `digdig` `48790/transcript^222`, `docs/specs/relays.md` L986)*
    > "ok, I guess it sounds simple enough"
    *(2026-10-28, `digdig` `48789/transcript^1249`, originally approving public `RelayMap` before `Live<Arc<[Relay]>>` replaced it for per-URL multi-`Relay` pooling on 2026-12-02, `docs/specs/relays.md` A40)*
    > "things I thing we should be able to peek
    > * total events in event store
    > * total connections and subscriptions
    > * total known relays"
    *(2026-11-02, `digdig` `49079/transcript^342`; confirmed 2026-11-06 `^492`: `"2. 1"` = only relays fava created, `docs/specs/relays.md` L942–956)*
    > "do we have any widget that shows relays in the pool? I would like it mounted to it shows in the status bar whatever relays we have in the pool and something like [connected-indicator] x [connecting-indicator] y....\" and whatever other states"
    *(2026-11-03 18:29 UTC, `digdig` `49112/transcript^1571`, `docs/specs/relays.md` L1005)*

- **FR-005 (Live pool-wide open-request introspection without creating demand)**: `FavaRelayPools::open_requests()` MUST expose a `Live<usize>` summing open wire `REQ`s (`Relay::subscriptions().len()`) across all pooled `Relay` instances currently in the pool (including multiple pooled `Relay`s for the same URL after an account split and any `Relay`s created later), rising as requests open and falling back to zero as they drop, without creating relays or connection demand when observed.
  - Verbatim quotes:
    > "things I thing we should be able to peek
    > * total events in event store
    > * total connections and subscriptions
    > * total known relays"
    > "1. both, depends on the context"
    *(2026-11-02 & 2026-11-06, `digdig` `49079/transcript^342`, `^492`, `docs/specs/relays.md` L942–956)*

- **FR-006 (No artificial relay caps or local-address filtering)**: `FavaRelayPools` MUST NOT enforce a global cap on the number of relays held in the pool and MUST NOT filter out local or private relay URLs (such as `ws://127.0.0.1:...` or `ws://localhost:...`).
  - Verbatim quotes:
    > "Non-important. Don’t over-validate and artificially limit shit. Rather under validate than over validate. Always"
    *(2026-09-02 05:12 UTC, Claude Code `034e23e7-a971-407d-9e19-00326637f8f9`, `docs/specs/relays.md` L379)*
    > "* I don't want to filter out 127.0.0.1 relays -- at least not now, maybe later we add some stuff on this space -- update pad"
    *(2026-09-24 08:17 UTC, Claude Code `7ec41cf4-7041-455e-a0e3-c30728765bf5`, `docs/specs/relays.md` L905)*

- **FR-007 (Pool-wide connectivity check via `check_connections`)**: `FavaRelayPools::check_connections(&self)` MUST iterate `relays.snapshot()` lock-free and invoke `Relay::check_connection()` on every pooled single-socket `Relay` (covering all URLs and concurrent NIP-42 account-split sockets) without creating new relays or connection demand.
  - Verbatim quote:
    > "the app could tell fava, \"bro! I think we're online but we werent a second ago, check your sockets!\""
    *(2026-12-03, `docs/EXPLICIT_REQUIREMENTS.md`, `docs/specs/relays.md` A68)*

### Key Entities

- **`FavaRelayPools`**: Cloneable handle to the shared per-URL relay pool (`Arc<Inner>`). Clones share `by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>`, `relays: Value<Arc<[Relay]>>`, transport, `EventInput`, and `req_debounce`.
- **`FavaRelayPoolsBuilder`**: Cloneable setup-time configuration holding the shared `Arc<dyn fava_relay::Transport>` and `req_debounce: Duration`, completed into `FavaRelayPools` by `build(EventInput)`.
- **`Relay`** (`fava-relay`): Strictly single-socket relay handle created and pooled by `FavaRelayPools`; owns its own connection demand, reconnect loop, `Relay::authentication() -> Live<RelayAuthState>`, `Relay::account_match()`, `Relay::is_idle()`, `REQ`s, sends, notices, and NIP-11 document.

---

## Explicitly Excluded & Superseded

These items MUST NOT be implemented in `fava-relay-pools` or encoded as required behavior in its BDD suite:

- **Global relay caps / artificial pool limits**: Rejected by Pablo's general anti-over-validation rule on 2026-09-02 (`034e23e7-a971-407d-9e19-00326637f8f9`).
- **Relay routing, scoring, or ranking inside the pool**: Floated as spitballing on 2026-09-10 (`1184/transcript^74`) and explicitly parked the same day (`794/transcript^995`: "ranking relays, something for the future, to keep track of, not to do now at all").
- **Relay blocklists / NIP-51 blacklist gates inside the pool**: Floated as "food for thought, not something we need to address right away" on 2026-08-11 (`17539/transcript^4554`).
- **Local/private address filtering (`127.0.0.1`, `localhost`, `192.168.*`)**: Explicitly turned off on 2026-09-24 (`7ec41cf4-7041-455e-a0e3-c30728765bf5`).
- **Pool-owned NIP-11 document fetching**: Rejected on 2026-09-15 (`1189/transcript^787`: "why would nip-11 be something relaypool owns? its obviously something about an individual relay, not a relaypool").
- **Eager per-`(RelayUrl, Option<PublicKey>)` keying in the pool**: Approved 2026-09-18, **superseded 2026-11-02** (`48995/transcript^94`, `^118`, `^241`; commit `ae9dcf26`). Unauthenticated accounts share one `Relay` per canonical `RelayUrl`; separate `Relay`s for one URL are spawned only after an existing `Relay` becomes attributed in place to another account.
- **1:1 `RelayMap = BTreeMap<RelayUrl, Relay>`**: **Superseded 2026-12-02** by `Live<Arc<[Relay]>>` (`015-relay-pool-connections`) so `FavaRelayPools` pools multiple single-socket `Relay` handles per URL without multiplexing sockets inside `fava-relay::Relay`.
- **Runtime `set_req_debounce(...)` mutation**: Rejected on 2026-11-04 (`50706/transcript^247`: "I don't need to change it beyond setup!() use -- whatever is simplest; I don't need anything complex -- KISS").
- **Folding `RelayPool` back into `fava-relay` or keeping a private relay registry inside `fava`**: Rejected on 2026-09-15 (`1189/transcript^591`) and extracted on 2026-10-23 (`48262/transcript^6251`).

---

## Underdefined / Ambiguous Edges & Agent-Chosen Details *(Not in BDD)*

The following gaps, tensions, and agent-chosen implementation details are noted here rather than invented as user requirements:

1. **Retention of ≥ 1 `Relay` per URL vs weak/idle eviction of all `Relay` entries (`docs/specs/relays.md` A38, A64)**:
   - *Current code*: `FavaRelayPools` stores strong `Relay` handles in `by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>`. On lookup it prunes redundant extra `Connection::Disconnected` + `Relay::is_idle()` `Relay`s for that URL (preventing unbounded growth after account splits) while always retaining at least one `Relay` per known URL (`relays_keeps_a_relay_after_every_handle_is_dropped`). Idle socket teardown happens immediately inside `fava-relay` when the last demand drops (zero grace timer).
   - *Open question*: Pablo never explicitly decided whether the last `Relay` for a long-unused URL should eventually weak-evict (losing `Disconnected` history/identity) or remain retained for the pool's lifetime as today.
2. **Historical connection-demand placement split (`docs/specs/relays.md` A35)**:
   - On 2026-09-09 (`986/transcript^405`, `^1387`) and 2026-09-10 (`794/transcript^3273`), Pablo spoke of `fava-relay-pools` receiving connection demands and deciding when to connect/disconnect (qualifying it as "not to be taken literally"). On 2026-09-15 he agreed to a plan where each `Relay` manages its own demands. Today `fava-relay-pools` holds no connections and places no demands; each single-socket `Relay` returned by `relay(url, account)` owns its own connection demand.
3. **Serialization mutex during `relay(url, account)` selection, pruning, and creation**:
   - `Inner.by_url: Mutex<BTreeMap<RelayUrl, Vec<Relay>>>` (`crates/fava-relay-pools/src/lib.rs`) serializes selection, redundant idle extra pruning, relay creation, and `relays()` snapshot publication so concurrent lookups for the same URL share one unauthenticated `Relay`. This is an agent implementation detail, not a user-specified mechanism.
4. **UniFFI Swift projection (`crates/fava-relay-pools/src/uniffi.rs`)**:
   - Under feature `uniffi`, `FavaRelayPoolsBuilder` projects `new(transport:)` and `reqDebounce(_:)` for Swift assembly of `Fava`; runtime `FavaRelayPools` lookup/introspection methods are not projected directly (only `Fava.openRequests()` via `fava`).

---

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: 100% of verified user-described requirements (`FR-001` through `FR-006`) are covered by passing, unskipped executable Cucumber BDD scenarios in `crates/fava-relay-pools/tests/features/*.feature` (`fail_on_skipped()` enabled).
- **SC-002**: 0 BDD scenarios encode excluded features (global caps, scoring/ranking, blocklists, local-address filtering, pool-owned NIP-11, eager per-account pool keys splitting unauthenticated accounts, or runtime debounce mutation).
- **SC-003**: `fava-relay-pools` remains a thin pooling crate depending only on `fava-relay`, `fava-primitives`, `fava-live`, `fava-event-model` (and optional `uniffi`/`fava-uniffi`), with zero routing, scoring, blocklist, or NIP-11 ownership.
- **SC-004**: `cargo test -p fava-relay-pools --test bdd`, `rustfmt --edition 2024 --check crates/fava-relay-pools/tests/bdd.rs`, and `cargo clippy --no-deps -p fava-relay-pools --test bdd -- -D warnings` all pass with zero warnings.
