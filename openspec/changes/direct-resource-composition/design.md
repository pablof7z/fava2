## Context

See [proposal.md](proposal.md). Source baseline: `d9a16e8`; settled input: Pad `fava2/2026-09-routed-req-resource-ownership`, plus the approved send-first, Accounts-owned signing revision and inherited `scoped(...)` follow-up.

| Current evidence | Cost to remove |
| --- | --- |
| `crates/fava/src/lib.rs`: `EventsAccess`, `AccountsAuthenticationSigner`, `PublicationRouting`, `spawn_delivery_attachment` | Three domain adapters and one external delivery executor |
| `crates/fava-publications/src/lib.rs`: `SendDemand`, `send_demand`, `record_delivery` | A second execution representation and caller-chosen lifecycle transitions |
| `crates/fava-subscriptions/src/lib.rs`: query `Node`, `RouteRegistration`, `PendingProjectionSource` | Route execution depends on a crate also importing Publications |
| `crates/fava-relays/src/autonomous.rs`: `run_read`, `run_send` | Repeated authentication eligibility mechanics and public worker phases |
| `crates/fava-relays/src/connection.rs`: `send_episodes`, capacity 64 | Same-event socket isolation and historical admission bookkeeping |

Verified against local master `d9a16e800208bc624111db5995c4813d3ab689b8`; no Git remote is configured. Production manifests confirm the proposed dependency direction. Subscriptions' Publications dependency serves pending projections and accepted-event/publication-ID links (`crates/fava-subscriptions/src/lib.rs:349-365,458,1166`); both remain.

Explicit conflicts and corrections:
- `docs/architecture/routing.md:3,87-105` and `openspec/changes/extract-pure-routing/specs/pure-routing-calculation/spec.md:9,81` require pure routers and Subscriptions-owned route execution. This change supersedes both requirements. Router implementations may do I/O; the engine moves to Routing. Historical changes stay untouched; implementation updates current architecture docs.
- Master permits publication fallback during unresolved discovery (`crates/fava-routing/src/lib.rs:1065-1093`). The new per-person successful-empty gate applies to publications too. This is an intentional behavior change, distinct from the unchanged delivery retry policy.
- A weak configured router alone does not break every cycle: `Node.owner` is strong at `crates/fava-subscriptions/src/lib.rs:1197`, and that owner retains Publications through `pending_source` at line 562. Section 3 covers this transitive back-reference.
- The explorer both asserts on route reasons at `examples/e2e/relay-query-routing-explorer/src/main.rs:563` and displays them at line 743; these are live routing values, not the Publications codec. Subscriptions also derives the otherwise unused `relay_author_qualified` flag from Outbox at `lib.rs:1254`. Consumer cleanup must include these, not just the stored field.
- The previous proposal's query extraction and blanket unchanged-codec rule are replaced by sections 3 and 7. No new query runtime; destination reason metadata is the sole planned codec change.

## Goals / Non-Goals

**Goals:** one owner per resource, direct dependency handles, one query evaluator, meaningful consumer observations, and independently useful deletion slices. A publication must work without constructing `Fava`.

**Non-goals:** another event bus, generic workflow engine, new routing DSL, independent query evaluator, duplicate-publication optimization, store reset, general authenticated pooling policy, broader filter optimizer, or automatic uncertainty retries. Public scoping is captured below but deferred as explicitly permitted by the user. Current stop-on-unconfirmed behavior remains a Publications-owned policy for this migration; its location changes, not its behavior.

## Decisions

### 1. Direct resource ownership, not a relocated attachment

```text
Fava.publish -> Publications: durable intent
                  |-- Routing: retained route -> selected destinations
                  |-- Accounts: wait-and-sign -> signed event
                  |-- Events: local acceptance
                  +-- Relays: retained publish for each destination
                                |-- connection demand NOW
                                |-- ready + eligible -> EVENT
                                +-- receipt/error -> Publications commits progress
```

Publications keeps one private live entry per durable publication, with its route, signing request and per-destination publish handles. It consumes those handles' current facts directly. No whole-ledger send-demand projection is exported or scanned by another executor. The durable record contains intent, exact signed candidate, destinations and delivery facts; it contains no live handles. Publication observations do not control durable intent lifetime.

Relay operations release active demand when finished; retaining their final result does not retain a connection. Publications must retain an observed result through its own recording attempt without a second global outcomes map. Recording errors fail the owner truthfully; no in-memory receipt is reported as a committed result. External callers cannot set delivery states.

Rejected alternative: move `spawn_delivery_attachment` into Publications unchanged. That preserves the extra scheduler and mirrored work representation.

Do the sending half first:

```text
existing routing -> Publications -> Relays
                         ^            |
                         +-- outcome -+
```

Adding `fava-publications -> fava-relays` creates no dependency cycle today. Keep existing routing and signing while moving send handles into each publication. Delete the demand export, public delivery setter and Fava attachment together. Explicit-destination publishing proves this slice without Fava; composed routed publishing keeps using its existing routing adapter until the later routing migration. No query extraction is needed.

### 2. Accounts owns waiting for a signature

`fava-accounts` already owns `sign`, `can_sign_as`, `live()` and signature validation. Add a wait-and-sign operation there returning an observable request handle. Fix the event and author once; wait for that author's signer, then reuse Accounts' signing implementation outside transition locks. Existing immediate `sign` behavior need not change. No new `fava-sign` crate, signing cache or deduplication policy.

Publications keeps this handle for unsigned work; already signed input bypasses it. Relays constructs AUTH and uses the same Accounts operation. Relays alone checks whether the result still matches the permitted current challenge/session. Accounts neither publishes nor authenticates connections.

Remove Publications' duplicate signing scheduler and Fava's `AccountsAuthenticationSigner` after migrating both consumers. Keep current materialization types and durable candidate encoding; their redesign is not required to move signing work. Request release ignores late results; shutdown accounts for actual in-flight signer work. The exact method signature is an implementation detail, not a second signing abstraction.

### 3. Routing owns the engine; routers own their lookups

Publications asks the engine for a `Route` and observes its growing selected-relay list. Reads receive exact filters for each selected relay. Consumers neither enumerate routers nor interpret ordinary/fallback status, discovery completion or destination reasons. The engine owns those decisions.

Cargo dependencies (arrows mean imports):

```text
app / fava assembly -> router crates and shared engine construction

fava-router-* -> fava-subscriptions -> fava-publications -> fava-routing
fava-router-* -----------------------------------------> fava-routing
fava-subscriptions ------------------------------------> fava-routing

fava-routing -> events, live, queries (vocabulary only), runtime primitives
fava-routing -X-> router crates, subscriptions, publications
```

The app installs implementations of Routing's `Router` trait; Routing imports no concrete router crate. Publications and Subscriptions import Routing directly and share one engine. Subscriptions keeps its evaluator, shared nodes, pending projections and accepted-publication links. There is no `fava-query-runtime` crate and no second reader.

Replace the mandatory `reads()/choose()` split with a request returning live router-owned output. A router may execute its own cache/subscription lookups, or return static results. Outbox uses Subscriptions for accepted kind-10002 data from fixed indexers. Routing never looks up a relay list or owns those subscription handles directly. Routers may keep pure route-picking helpers for tests; purity is not the trait contract.

Each router request publishes a complete current value containing accumulated candidates with covered portions, plus initial-check progress for each portion. A portion identifies the relevant person and request constraints/role, not just a bare pubkey. This handles Alice/Bob reads and publication author/recipient checks without leaking router identity into Publications.

| Router reports to engine | Engine does |
| --- | --- |
| New candidate for Alice | Select a bounded subset and add exact relay/filter assignments immediately |
| Still checking Bob | No Bob fallback |
| Bob check failed or owner disappeared | Keep failure distinct; no Bob fallback |
| Successfully finished Bob, no usable candidate | Allow fallback only when every applicable ordinary router finished Bob successfully and none supplied a usable route |
| Router is not applicable to Bob | Finish that check without candidates; do not leave an eternal pending check |
| Ordinary Bob route after fallback | Add the ordinary route; keep already selected fallback |

Ordinary/fallback roles are engine configuration, not inferred from router crate names or reason labels. Zero ordinary routers means there are no ordinary checks to wait for, but only after configuration is installed. Initial check completion is not the end of live discovery: Outbox keeps its subscription after EOSE for later lists. Failed checks can later recover; unrelated wakes do not manufacture successful completion. Preserve existing selection bounds and exact fragments.

```text
Outbox -> Subscriptions: accepted-only, fixed-indexer lookup
Relays -> Events -> Subscriptions result changes
Outbox rereads -> updates its own candidate/check value
engine wakes -> rereads -> updates its own Route value
Publications / Subscriptions wake -> reread selected destinations
                                  -> create their own relay work
```

No owner calls another owner, emits a foreign wake, or drops foreign resources while holding its transition lock. Read other owners outside the lock; admit only still-current work under the local gate; notify/release outside it. Router snapshots accumulate candidates and completion evidence, so coalesced wakes cannot lose either. Close/replacement invalidates old work before release; a late update cannot restore it.

Router lookups use the existing Subscriptions evaluator through an accepted-only, non-routing support entry point. Preserve its static and dynamically evaluated source checks: cache/local and explicit fixed-relay sources are allowed; routed sources are rejected before acquiring demand, including later query-map branches. Do not implement this restriction through another evaluator or a task-local flag. Ordinary app queries keep pending data and routed acquisition.

Startup and ownership:

1. Create one engine awaiting router installation. This is not an installed empty configuration: queued/recovered route requests cannot interpret it as successful absence.
2. Create Publications with that engine, then Subscriptions with Publications and the same engine. Recovered routed work waits on its existing Route; it needs no second publish or second installation into Publications.
3. Construct router instances with non-owning Subscriptions access and fixed indexers. `execution_clone()` already omits `OwnerLifetime` (`lib.rs:2454-2461`); make the non-owning contract explicit and usable by router crates, without storing an ordinary strong Subscriptions clone.
4. Install the router set and its ordinary/fallback roles once; activate queued requests and expose the assembled app. Installation is construction, not a facade runtime worker. Empty configuration is a deliberate installed value; owner shutdown during installation rejects and releases prepared work.

The engine strongly owns configured routers, but keeps only weak registrations of live Route work. A Route owns its request handles; each router request owns only its support subscriptions and tasks, not a strong Subscriptions lifetime. Break the remaining node-to-owner back-edge in the existing evaluator: query nodes use a weak owner reference, upgrade only for bounded work, and close when that owner closes or disappears. Async waits must not keep an upgraded owner alive. This preserves shared nodes and the existing owner-close contract without a separate support engine.

Dropping the final Route handle releases each router request and its support claims, including unfinished and post-EOSE discovery. Unrelated routes/app subscriptions keep their own claims. Finished immutable snapshots retain no work. Router config stores no strong per-request registry; tasks keep no self-retaining live handle. Shutdown covers engine and router tasks as well as the existing owners.

Delete `PublicationRoutes`, Fava's `PublicationRouting`, Subscriptions' old route registry/executor, and engine-facing typed-query declaration machinery after both consumers migrate. Move required route lifetime/composition behavior to the engine, not the query evaluator. Remove router-inspection/reason fields from consumer Route observations and the unused reason-derived read flag; keep source/provider facts that actually describe acquired events and REQs.

Rejected alternatives:

- Extracting a query runtime was only necessary under the old pure-router restriction. Routers owning their lookups removes that premise.
- Publications importing Subscriptions directly would still create a Cargo cycle. A concrete router importing Subscriptions does not: Routing imports no router crate.
- A new Publications routing callback adapter would hide ownership again. Direct use of the engine needs no such facade.
- A strong Subscriptions clone in router config, or a strong owner captured through support nodes, would create object cycles even with acyclic Cargo dependencies.
- Making the engine parse kind-10002 data would move Outbox policy into Routing.

### 4. Relay operations consume their own prerequisites

Publish/read registration immediately retains generic connection demand. Publications does not wait for ready and then submit, or watch authentication and republish. A shared relay-local readiness check combines pending operation, current connection and permitted current authentication. Read/send-specific reply handling stays local; authentication waiting/resumption mechanics are shared.

Relays directly consumes Events and Accounts, removing Fava's domain adapters. Keep platform `Transport` injection: physical I/O is a genuine replaceable boundary. Any private erasure needed for generic owners stays at construction, performs no domain-policy translation and owns no separate runtime.

| Trigger | Owner and action |
| --- | --- |
| First relay demand | Connection owner connects/retries immediately |
| Group deadline and connection ready | REQ owner sends the sealed group |
| AUTH challenge | Relays selects permitted identity and requests a signature from Accounts |
| Signed AUTH and matching acceptance | Relays updates current authorization; still-needed blocked work resumes |
| EVENT frame | Relays orders acceptance through Events; source progress waits for prior acceptance |
| Receipt | Publications observes its relay publish and commits its progress |
| Final operation release | Relays cancels unopened work or orders CLOSE; connection closes after final claim/cleanup |

No generic `authenticated=true` wake replays finished work. Read-filter authors are not authentication identities. AUTH success does not mean ordinary EVENT acceptance.

### 5. Keep the settled REQ behavior

```text
offline: cached Alice list -> Alice fragment demand -> connect starts
         cached kind-0 data -> app immediately
         discovery retained; Bob pending
online:  ready + due -> REQ
EOSE:    no Bob list -> fallback Bob fragment; discovery stays live
later:   Bob list -> ADD ordinary Bob fragment; KEEP fallback
release: close all query-owned fragments/support; unrelated claims survive

Alice 0 ms + Bob 5 ms, same ready relay -> one REQ at original 20 ms
same arrivals, ready 80 ms             -> connect at 0, send at 80 ms
Bob 5 seconds after sent Alice REQ     -> new group; no rewrite of Alice
Alice joins active Alice/Carol REQ     -> attach; no wire send; cache results
```

Preserve native limits, source-qualified results, provider-attributed EOSE history, processed-versus-observed initial response, bounded queues, additive fallback and shared accepted event payloads. Twenty milliseconds and the existing bounded ordinary/fallback selection are engineering defaults, not new configuration surfaces. No new cache or reply-history store.

### 6. Repeat publication is ordinary sending

Delete used-event-ID history, its capacity admission branch and same-event connection isolation. Maintain only ordinary active reply dispatch by event ID on the relevant connection. Multiple waiting callers can observe that event's response; no independently fresh ACK per local intent is promised. Do not replace isolation with receipt caching, deduplication or shared-flight coordination. Identity/consent compatibility still applies to every connection.

### 7. Exact deletions; keep the other types initially

| Type or API | Change |
| --- | --- |
| `SendDemand`, `PublicationsSnapshot::send_demand()` | Delete in the first send-ownership slice |
| Public `record_delivery` | Delete in that same slice; callers cannot choose delivery state |
| Fava delivery attachment and its work/result maps | Delete in that same slice; do not relocate the global scan |
| `AccountsAuthenticationSigner` | Delete when Publications and AUTH use Accounts wait-and-sign |
| `EventsAccess` | Delete when Relays directly uses Events |
| `PublicationRoutes`, `PublicationRouting` | Delete in the shared-engine migration |
| Publications' destination reasons and fixed 0–4 encoding | Delete from the runtime/public API and new writes; accept old fields only in the private decoder |
| Consumer Route router-inspection/reason fields; unused reason-derived read flag | Remove in the consumer migration; preserve actual source/provider facts |
| `RelayReadPhase`, `RelayReadEnd`, `RelayDocumentState` | Keep initially |
| `MaterializationState`, `PublicationsCondition`, durable candidate fields | Keep initially |

There is no catch-all enum cleanup task. Removing any of the kept types needs a concrete replacement for its consumers and a separate decision.

Keep durable intent, event identities, destinations and delivery meaning. Publications reads the actual relay outcome and chooses its durable consequence; Fava no longer translates every `Ended(_)` into `Stopped`. The underlying outcome remains readable even when Publications stops the delivery. This does not promise new persisted reason fields or change the baseline stop-on-unconfirmed policy. Old stopped deliveries remain stopped; old accepted deliveries do not resend. Store failure is not graceful shutdown. The sole codec change is removal of destination-reason metadata:

- Drop `AcquiredDestination.reasons`, its accessor, merge-only updates and Publications' `DestinationReason` dependency. Store selected relay URLs, not router classifications or opaque replacement labels.
- Current JSON uses required `WireDestination.reasons: Vec<u8>` with `deny_unknown_fields` (`lib.rs:2254-2258`). The new private decoder accepts that legacy field as optional numeric data and discards it without interpreting 0–4. New writes omit it. Other unknown-field and data validation remain strict.
- This is a read-compatible, lazy codec migration: old bytes remain untouched on open; the next ordinary atomic commit writes destinations without reasons. The Redb table and all intent/event/delivery fields stay unchanged. No startup ledger rewrite or reset. Old binaries need not read new records; restore a pre-upgrade backup before downgrading.
- Prove legacy records with every old reason value decode, commit, and reopen with identical relay sets, publication/event IDs and delivery states. Metadata removal cannot resend accepted work or revive stopped work. Test failed/indeterminate writes through the existing store contract.
- The routing explorer displays selected relays, exact filters and actual query/source results. Remove router-count/order/reason assertions and reason/attribution output; test fallback ordering with controlled router/engine witnesses, not a persisted reason or a sleep-based inference.

### 8. Follow-up: one inherited `scoped(...)` operation context

The intended public verb is `scoped`, replacing a collection of unrelated account/cache/relay wrappers. The following is the user's illustrative API, not current or compilable Rust:

```text
fava.scoped({ with_account: bob }).publish(event)

fava.scoped({
  with_account: bob, use_cache: true, use_relays: true,
  relays: [relay1, relay2]
}).subscribe(
  fava.query({ kinds: [0], authors: [fava_nip02::follows_for(bob)] })
)
```

`fava_nip02::follows_for` is illustrative; do not create that crate/helper as part of this change merely to match the sketch.

Required follow-up behavior:

- A scoped handle is an immutable view over shared owners, not a new runtime/pool/store and not mutation of a global current scope.
- Execution binds the effective context once. The follows query, outer kind-0 query, later dynamically created children and their routing/signing/relay dependencies inherit it. Query construction time must not accidentally bind unrelated ambient settings.
- Each owner consumes only relevant context: Accounts signing uses the requested author; read execution uses cache/relay policy; connection/auth uses permitted identity/access. A scope is not a universal service locator or a command to unrelated owners.
- Scope identity affects sharing where semantics differ. Shared physical REQs may still be reused when compatible, without sharing incompatible result/source policies.
- Explicit account selection does not rewrite the author of an already signed event or imply signing as the authors being queried. Querying Bob's follows as Alice is a legitimate distinction.
- Cache and relay preferences are independent. Relay-disabled execution must not secretly acquire discovery REQs. Cache-disabled semantics, persistence writes, explicit source constraints and nested override precedence require a dedicated follow-up contract before implementation.
- Preserve one canonical context vocabulary across entry points. No separate publication-scope, signing-scope and subscription-scope hierarchies. No ambient task-local context.

Sequence: complete direct resource ownership first; then specify and implement the public scope verb across the entire query graph in one coherent slice. This change introduces no placeholder scope crate, generic context framework, cache switches or compatibility aliases. Keep account/access inputs explicit and immutable now so the follow-up composes them rather than repairing ambient state. The exact public scope type and cache/relay override semantics are intentionally outside this change's acceptance boundary.

## Risks / Trade-offs

- A weak router can still acquire a strong back-reference through a subscription → break node-to-owner retention and test dropping the last Route and owner both with and without active discovery.
- Pending projections are intertwined with evaluation → test dynamic queries consuming pending data as well as accepted-only router discovery; do not silently drop pending semantics.
- Moving result handling can hide meaningful failure → test the original relay outcome remains readable even when Publications records a stopped delivery.
- Signature/ACK arrives after release → owner-local relevance checks and controlled completion/release tests; no state changes from stale work.
- Durable progress and ephemeral handles have different lifetimes → retain final facts without I/O, prove legacy reason-field migration and immediate Redb reopen.
- Repeat-publication semantics relax old tests → change only the unwanted unique-receipt requirement; retain event/connection and AUTH correlation.
- Scope follow-up could leak into this change → no new cache/network options here; acceptance of the nested-query requirement is recorded, not falsely claimed implemented.

## Migration Plan

1. Test current behavior and record the import/API baseline.
2. Make Publications own relay sends; delete the export, setter and Fava attachment together. Keep existing routing and signing for this slice.
3. Add Accounts wait-and-sign, then share relay AUTH waiting and simplify repeat sends; remove signing/Events adapters while preserving connection/grouping behavior.
4. Change Router to router-owned live work and move the engine to Routing. Keep the evaluator in Subscriptions; establish fixed-source checks, weak back-references and startup gating together.
5. Wire both consumers to the same engine; delete route adapters/old route execution and migrate destination-reason storage and explorer checks as specified above.
6. Migrate remaining consumers/builds/docs and prove persistence, release and integrated behavior. Keep the other types and codecs listed above.
7. Hand off the scoped-context design from section 8; do not implement scope in this change.

Each implementation slice must leave its migrated path usable independently. Stop a slice if it requires dual schedulers, fallback to the old path, or a second evaluator. Roll back the specific unmerged slice, never reset unrelated work or durable data. Only the destination-reason field migration is authorized; preserve a backup for downgrade.

Acceptance ratchets: facade domain-runtime adapters/executors 4→0; exported publication demand/setter APIs →0; one query evaluator remains in Subscriptions; Routing imports no concrete router or Subscriptions; consumer router-taxonomy dependencies →0; duplicate AUTH eligibility paths →1; used-event history/isolation →0; no new receipt cache, orchestration framework or compatibility aliases. Verify existing Cargo/Nextest, doctest, Clippy, fmt, build-parity and real-fixture Bazel gates on a stable source revision. No tests were rerun merely to create this proposal.
