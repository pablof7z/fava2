## Context

See [proposal.md](proposal.md) for motivation and scope. The design is constrained by the current `fava2/architecture` pad and its `docs/architecture` mirror, especially `events.md`, `subscriptions.md`, `persistence.md`, `queries.md`, and Slice 1 in `mvp-plan.md`. A targeted read on 2026-09-05 found the canonical pad and those mirrored files content-equivalent apart from trailing newlines; this change does not revise them.

Current project evidence is deliberately thin:

- HEAD is `a9600db5a3a2f4a76f38f09cde3e91aa497334b8a`; the only root production target is a Rust Bazel binary whose `src/main.rs` prints `hello, world`.
- The root has no `Cargo.toml`, and `cargo metadata --no-deps --format-version 1` fails because no workspace exists.
- `BUILD.bazel` declares no test target. In the managed workspace, both `bazel query //...` and `bazel test //...` stop before analysis because Bazel's configured output base is not writable. This is an environment/build-entry failure, not passing or failing product evidence.
- Existing `examples/e2e/*` explicitly describe architecture targets that do not compile yet. The `reactive-feed` example proves the desired one-query/one-retained-handle product shape but requires later Accounts, reactive values, relay state, and NIP-29 work.
- The worktree already contains user-owned edits to architecture, examples, experiments, and notes. Implementation must add or edit only paths named by this change and must recheck overlap before every slice.

## Goals / Non-Goals

**Goals:**

- Establish compilable owner boundaries and a repeatable Cargo+Bazel test surface before adding domain behavior.
- Make Events production code rather than an illustrative type: verified ingress, coherent snapshots, owner-local revisions, lifecycle, occurrence facts, bounded changes, and clock-driven expiry.
- Make `EventStore` mandatory while keeping it a narrow Events implementation boundary.
- Deliver the smallest retained Subscription that exercises the real ownership chain: an explicit-source raw event query over Events, synchronous opening, immediate current state, and later wake-and-reread on the same handle.
- Leave interfaces in the direction required by later Publications, Relays, Routing, typed projections, and Mosaico without implementing their behavior early.

**Non-Goals:**

- No Accounts owner, signer, unsigned builder, Publication state, pending projection, or publication-to-event promotion.
- No routed selection, semantic relay demand, wire request, connection, EOSE/source progress, authentication, or transport.
- No typed protocol projection, current-account query root, reactive `ValueSet`, correlated selection family, or NIP-29 package.
- No durable EventStore, event eviction, garbage collection, restart-retention claim, or completed failure/recovery policy for autonomous expiry on a fallible store.
- No compatibility API, old-Fava adapter, Mosaico dependency change, or edits to existing aspirational e2e scenarios.

## Decisions

### 1. Start with four ownership-aligned crates and one workspace

Create a root Cargo workspace and matching Bazel targets for:

```text
fava                         assembly and app-facing delegation
fava-events                  accepted event owner and EventStore contract
fava-event-store-memory      MVP EventStore implementation
fava-subscriptions           raw queries, derived current results, retained handles
```

`fava-subscriptions` depends on the public Events read/change surface, never on a concrete store. `fava-event-store-memory` implements a contract owned by `fava-events`. `fava` constructs and delegates to Events and Subscriptions but owns no second state. A shared primitives crate is not created speculatively; a small value type stays with its owner unless a concrete dependency cycle proves a neutral home is necessary.

The current `fava2` binary is either removed or converted into the runnable lifecycle scenario; it does not remain a misleading production placeholder.

Alternative considered: port the old Fava crate graph or create every provisional MVP crate immediately. Rejected because the accepted plan says to start from owner boundaries and not copy the accreted implementation or add crates without an independently selected implementation need.

### 2. Keep EventStore domain-shaped and transaction-oriented

`fava-events` defines the store contract and the complete read/mutation vocabulary. Its stable shape is:

```text
read()      -> one coherent committed Events view
transact()  -> run one Events decision against a coherent view;
               atomically apply the complete mutation or nothing
```

The exact Rust spelling may use a generic store and an Events decision object so the transaction can remain atomic without making a generic closure part of an object-unsafe trait. That is an implementation choice, not a third store door. The mutation contains canonical event facts, occurrence and lifecycle changes, derived index changes, the next revision, and one bounded change description. The store validates transaction invariants such as revision continuity; Events decides event meaning.

The contract permits an associated backend error for later implementations. `MemoryEventStore` uses `Infallible` for ordinary reads and transactions. Events acceptance can therefore model a general store error without fabricating one on the MVP path. Autonomous expiry liveness for a fallible future store remains excluded until the architecture defines its blocked/recovery transition.

Alternative considered: CRUD methods such as `put_event`, `set_winner`, `delete_coordinate`, and `query_by_tag`. Rejected because they let protocol and lifecycle policy accrete into the storage API and make one logical Events transition partially visible.

### 3. Serialize Events transitions and publish immutable levels

One Events instance serializes its commands. The mutation path performs verification and one store transaction, then installs an immutable `EventsSnapshot`/revision as the owner's readable level, then emits a wake-only signal. Readers never take state from the signal.

The implementation may use a single owner task or an owner-local critical section plus an expiry driver, provided these externally testable ordering rules hold:

1. no two decisions commit against the same prior revision;
2. a dependant attaching before a snapshot read cannot miss a later revision;
3. a signal is emitted only after the complete new level is readable;
4. idempotent, refused, failed, and empty transitions emit no revision and no signal.

The change signal can carry a revision token for coalescing and missed-wake detection, but consumers always use that token only to decide to reread `current()` or request changes after a revision.

Alternative considered: publish event payloads on a broadcast channel and let each consumer build state. Rejected because notification payloads would become competing truth and late or lagged consumers could diverge.

### 4. MemoryEventStore keeps correctness state and only bounds deltas

The memory implementation uses owner-private collections for:

- canonical event by id;
- unique `(event id, relay)` occurrences;
- visible global, author, kind, and exact single-letter tag orderings keyed by `(created_at, id)`;
- replaceable/addressable coordinates and current winners;
- same-author deletion facts;
- usable expiry deadlines ordered by `(expiration, id)`;
- a bounded ordered deque of change descriptions.

Every index is derived from canonical accepted facts and lifecycle state inside the same transaction. Query planning selects one candidate family, merges values in that family, then applies the complete filter, winner/deletion/expiry visibility, and source-occurrence predicate before limit. Changing candidate strategy cannot change results.

Only the change deque has a configured bound. Crossing its floor yields `SnapshotRequired`; no accepted event, deletion, supersession, expiry, or occurrence fact is evicted. A new `MemoryEventStore` is empty by construction.

Alternative considered: bound the event cache for the first slice. Rejected because eviction can resurrect deleted or superseded data unless a separate retention design proves which lifecycle facts survive.

### 5. Events owns verification and all lifecycle decisions

Use one pinned, audited Nostr event representation/verification dependency for canonical id and Schnorr verification. Preserve its raw content and tag rows after verification. Protocol decoders are absent from this slice.

For an unknown id, Events verifies once before constructing the transaction decision. For a known id, byte equality returns the existing record and differing bytes are refused as `BadId`. A source relay is an input fact only when the call represents actual delivery; local acceptance supplies no source.

Replacement, addressable winner, deletion, and expiry decisions operate over the coherent store view and produce affected ids and coordinates. They do not physically discard canonical rows. NIP-01 ordering, same-author deletion, and tolerant NIP-40 parsing follow the capability spec and architecture documents; arrival order is never an ordering rule.

Alternative considered: let the Nostr dependency's in-memory database decide lifecycle. Rejected because Events must remain the semantic owner and later EventStore implementations must preserve identical behavior.

### 6. Drive one expiry wait from stored state

Events has a clock/wait abstraction with a production wall-clock implementation and deterministic test implementation. The store reports the earliest unprocessed usable timestamp; it owns no timer.

After startup and every completed transaction, Events compares the stored deadline with the current wait. An unchanged active deadline is retained. A changed deadline replaces it. When a current wait completes, Events consumes its identity, samples actual wall time, and supplies one due-time decision to `transact`. A successful completion always derives a fresh next wait, even if the timestamp is equal. A completion for a non-current deadline is ignored.

This is a signal-driven state machine, not an interval sweep, immediate retry loop, or traffic-triggered expiry path.

Alternative considered: scan for expiry on each event arrival. Rejected because an event would remain visible indefinitely during idle periods.

### 7. Implement a narrow explicit-source raw Query first

`fava-subscriptions` initially supports `Query<EventMatch>` built from one or more ordinary NIP-01 filters plus an explicit `ReadRelays::From(exact)` or `ReadRelays::OnlyFrom(exact)` per event selection. Filter alternatives are normalized as alternatives within the selection; axes inside one filter are conjunctive.

The `Routed` variant remains part of the accepted architecture but is not constructible through this slice's production assembly because no Routing owner exists. The slice does not reinterpret it as local-only. `From` and `OnlyFrom` affect local result matching exactly as specified, while their future acquisition demand has no consumer yet.

Equivalent normalized raw selections share Subscriptions-owned matcher/result nodes keyed by the complete filter plan, source mode, and exact relay set. The derived acquisition identity can be represented separately for forward compatibility, but no relay work is emitted. `From(R)` and `OnlyFrom(R)` therefore never share result identity accidentally.

Alternative considered: make a source-less query silently local-only. Rejected because it would collapse `Routed with no choices` into `From([])` and make later Routing adoption a behavior change.

### 8. Retain subscriptions as complete levels, not streams of events

Subscriptions attaches to the Events signal before capturing the Events revision used to evaluate an opening query. Under an owner-local lock it registers the immutable query, initial result, source revision, Subscription revision, and a per-handle level cell. Opening is synchronous and runs no network work.

A Subscriptions coordinator consumes Events wakes, reads changes after each node's source revision, and reevaluates only candidate nodes reached by affected ids/coordinates and occurrence changes. If Events reports `SnapshotRequired`, it rebuilds those nodes from one coherent Events snapshot. It commits all result/index updates before changing handle signals. Several Events changes may coalesce into one Subscription revision; `current()` is always the complete latest level.

Handles keep normalized nodes retained. Dropping one handle removes only its interest; equivalent remaining handles continue. Subscription indexes and membership are derived and rebuildable. This slice has no Publications or Relays input, so there is no placeholder owner state or fake source-progress value.

Alternative considered: return a stream of added/removed events. Rejected because consumers would own reconstruction, opening races would be harder to close, and later multi-owner propagation would have no complete-level contract.

### 9. Build parity is a gate, not an aspiration

The root Cargo workspace and Bazel graph name the same production `.rs` sources, tests, and example binary. Commit the Cargo lockfile and pin Bazel/Cargo dependency versions consistently. Add a documented Bazel invocation that accepts a writable output/cache root so managed and CI environments do not depend on one user's home cache.

Validation runs in increasing cost:

1. formatting and build-graph/source-parity checks;
2. per-crate unit and conformance tests under Cargo;
3. the same focused tests under Bazel;
4. the runnable lifecycle scenario through public assembly;
5. the full Cargo and Bazel test graphs.

No gate is reported green if the command stopped before analysis, compiled different sources, or ran only illustrative examples.

### 10. The slice proof is one real lifecycle, with separate internal falsifiers

Add a new runnable `events-lifecycle` scenario rather than changing the richer aspirational examples. It constructs Fava with `MemoryEventStore`, uses externally signed valid events, opens one explicit-source raw query synchronously, and retains the same handle. Its output records Subscription and Events revisions plus complete current event ids after acceptance, occurrence qualification, winner change, deletion, and expiry. It waits on handle changes and uses the controlled clock; it contains no polling and no store mutation backdoor.

Focused owner/store/subscription tests prove internal facts the scenario cannot honestly expose: atomic transaction visibility, one-time verification, index consistency, bounded-change fallback, expiry wait replacement and stale completion, opening races, irrelevant-change suppression, and no operational memory-store failure. A retained evidence file or CI artifact records exact commands and outputs when implementation is executed; planning text alone is never proof.

Alternative considered: declare the existing `reactive-feed` example the Slice 1 acceptance test. Rejected because that would either fake later owners or silently broaden the slice into Accounts, NIP-29, relay identity, and the full closed reactive query graph.

## Implementation Slices

1. **Executable skeleton** — add the Cargo workspace, aligned Bazel library/test targets, writable build invocation, empty owner crate boundaries, and a source gate that prevents duplicate implementations. Gate: both build graphs analyze and run one shared smoke test.
2. **EventStore contract and memory conformance** — define coherent views, Events decisions/mutations, revisions, bounded changes, and `MemoryEventStore`; add a backend-independent conformance suite. Gate: atomicity, freshness, no eviction, empty-transition, snapshot-fallback, and `Infallible` behavior pass under Cargo and Bazel.
3. **Production Events lifecycle** — add verification, occurrence facts, NIP-01 filters and indexes, replacement/addressable winners, same-author deletion, revision publication, and wake ordering. Gate: deterministic acceptance and lifecycle falsifiers pass with no Subscription code required.
4. **Clock-driven expiry** — add tolerant expiration extraction, one current wait, atomic already-due acceptance, deadline replacement, stale completion rejection, and fresh same-deadline waits. Gate: controlled-clock tests cover every expiry case in `mvp-plan.md` without traffic or polling.
5. **Retained raw Subscriptions** — add explicit-source raw queries, normalized nodes, synchronous opening, complete current levels, wake-and-reread handles, incremental Events changes, reverse membership, and `SnapshotRequired` rebuild. Gate: opening-race, occurrence, replacement, deletion, expiry, empty-source, drop-retention, and irrelevant-change tests pass.
6. **User-shaped proof and full verification** — add and run the public `events-lifecycle` scenario, then formatting, focused, and full Cargo+Bazel suites. Gate: retain exact command/output evidence and audit that no excluded owner, polling loop, compatibility path, or illustrative-only claim entered the change.

Each slice must leave both build systems green before the next begins. If implementation pressure reveals a boundary conflict with the accepted architecture, stop and update the OpenSpec change for review rather than repairing it with a bridge or second read path.

## Risks / Trade-offs

- **[Memory growth is intentionally unbounded]** → Keep only change descriptions bounded, expose `SnapshotRequired`, and state process-lifetime retention in public documentation and proof limits.
- **[A broad store API could fossilize backend assumptions]** → Enforce the two-door conformance suite and keep all lifecycle decisions in Events.
- **[Async owner machinery could make synchronous subscribe racy]** → Attach signals before snapshot reads and include adversarial opening-race tests that require eventual visibility without another event.
- **[Coalesced signals may be mistaken for change payloads]** → Make all consumers reread complete levels and test several commits before one wake is consumed.
- **[Incremental indexes can disagree with canonical state]** → Apply canonical facts, indexes, revision, and change description in one transaction; compare indexed results against a reference full scan in property tests.
- **[Wall-clock movement can expose expiry edge cases]** → Treat deadlines as absolute timestamps, resample wall time only when the current wait completes, and cover equality/replacement/stale completions deterministically.
- **[Only explicit source modes delay the default query shape]** → Require explicit construction in this slice and do not assign substitute semantics to `Routed`; later Routing adds that variant without changing `From`/`OnlyFrom` results.
- **[The runnable scenario could become a bespoke test API]** → Drive ordinary public assembly and signed-event acceptance; confine deterministic clock control to an infrastructure dependency also used by owner tests.
- **[Dirty-worktree overlap could overwrite accepted work]** → Recheck status and diffs before each implementation slice, never normalize unrelated files, and stage only change-owned paths.

## Migration Plan

1. Add build/workspace files and new crate/scenario paths without changing Mosaico or old Fava dependencies.
2. Land each implementation slice only after its Cargo and Bazel gate passes on identical sources.
3. Keep `MemoryEventStore` process-local; no schema, import, or migration command is introduced.
4. Do not advertise the new API to Mosaico until later slices add Accounts, Publications, Relays, protocol packages, and the explicit cutover.
5. Before downstream adoption, rollback is a source revert of this isolated Fava2 change. Because this slice writes no durable state and changes no consumer dependency, rollback requires no data repair.
6. After downstream adoption begins in a later change, that later change owns its clean-cut migration and rollback boundary; this slice must not preinstall a fallback facade.
