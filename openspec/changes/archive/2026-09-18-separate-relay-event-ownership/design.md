## Context

See `proposal.md` — Why. Current source has four related distortions:

- `Delivery { event, source }` is repeated per event although one relay pipeline batch has one relay URL.
- `Events<S>` carries the concrete store type through `Fava`, publications, tests, and examples. Relay and subscription crates each add a private trait only to erase that generic again.
- `RelayContext` owns no single fact. It combines transport construction, `Events`, authentication choices, reply configuration, all-relay task tracking, shutdown, and per-URL documents. `RelayPool` separately owns the URL-to-relay map.
- publication state stores each destination twice and each answer against a repeated event id. Its event is fixed before signing and is assigned only once; a publication cannot acquire a second event after answers exist.

NDK is precedent for the ownership split, not an API template. At commit `4b86acd13fe3c1284fddcb81a7f0d63e491db64a`, `NDKRelay` owns one relay's protocol execution, `NDKPool` owns the relay set, and the NDK instance owns app-wide signing, caching, and subscriptions:

- `https://github.com/nostr-dev-kit/ndk/blob/4b86acd13fe3c1284fddcb81a7f0d63e491db64a/core/src/relay/index.ts`
- `https://github.com/nostr-dev-kit/ndk/blob/4b86acd13fe3c1284fddcb81a7f0d63e491db64a/core/src/relay/pool/index.ts`
- `https://github.com/nostr-dev-kit/ndk/blob/4b86acd13fe3c1284fddcb81a7f0d63e491db64a/core/src/ndk/index.ts`

The Rust design uses explicit owned handles rather than NDK's back-reference to its top-level object.

## Goals / Non-Goals

**Goals:**

- one acceptance operation from local and relay callers to `Events`;
- one storage abstraction, erased at the owner that uses it;
- one owner for each relay protocol execution and a separate owner for pooling;
- batch facts represented once;
- explicit verified state at the store boundary and final retention reported by the store;
- publication state containing only destinations and relay answers that actually exist;
- unchanged wire, cache, retry, demand, and observer behavior.

**Non-Goals:**

- changing direct EVENT decoding, SQLite event representation, query materialization, filter matching, or batch-size policy;
- adding pool-level relay observation methods; demand-free observation stays on the individual `Relay` once merely holding it no longer demands a connection;
- changing publication stopping or per-publication observation from `stop-publishing`;
- adding a second storage trait, relay acceptor, unchecked verified constructor, compatibility API, or publication-format migration.

## Decisions

### 1. acceptance takes events and batch facts separately

The one acceptance operation takes an ordered event sequence and one `Source`.

Illustrative Rust shape:

```rust
pub fn accept(
    &self,
    events: impl IntoIterator<Item = Event>,
    source: Source,
) -> Vec<Result<(), AcceptError>>;
```

The exact iterator parameters may use slices when that produces a simpler implementation; the semantic shape is fixed. A local call supplies one event and `Source::Local`. One relay pipeline supplies the events it already batches and its URL once. A heterogeneous source is several calls because it is several occurrences.

This deletes `Delivery` rather than renaming it. It also avoids cloning one `RelayUrl` and one `BTreeSet` per event. Batching remains exactly one store transaction; a wrapper around each event was never required for it.

Alternative rejected: keep `Delivery` because `EventStore::save` takes a slice. That treats the current signature as a requirement and preserves duplicated batch facts.

### 2. verification is a real type state and retention is a store report

`VerifiedEvent` lives in `fava-event-model` because it crosses from `fava-events` to `fava-event-store`. Its only constructor consumes an `Event`, verifies its canonical id, then its signature, and stores the valid event behind `Arc`. There is no unchecked constructor and no boolean trust flag.

`Events::accept` keeps the cheap gates ahead of verification:

1. refuse the call if closed;
2. ignore a recently seen ephemeral id;
3. classify persistent ids as held or unknown;
4. ignore an unknown replaceable that cannot beat the best known version;
5. verify everything else, including a held id that may add source facts;
6. plan removals and save the verified persistent events once;
7. stream only additions whose final retention is `Held`; stream verified ephemerals without saving.

`Retention::{Held, Dropped}` is one result per saved input after the entire transaction. It is not another state owner. It removes the post-save `has_event_id` loop and handles an input later replaced or deleted in its own batch.

Illustrative store shape:

```rust
pub trait EventStore: Send + Sync + 'static {
    fn save(
        &self,
        events: &[VerifiedEvent],
        source: &Source,
    ) -> Result<Vec<Retention>, EventStoreError>;
}
```

`has_event_id`, best-version/deletion queries, ordinary query, and count remain on the same trait. Store conformance requires the retention vector to match input length and order. A mismatch is a store error, not silently truncated work.

Alternatives rejected: an unverified known-copy path records false provenance; an id-only check ignores that Nostr ids exclude signatures; storing source inside `VerifiedEvent` recreates `Delivery`; a post-save presence query asks the store for a fact it just knew.

### 3. `Events` erases the one object-safe `EventStore`

`EventStore` loses `Clone` and its associated `Error`. Every operation returns cloneable `EventStoreError`, which wraps an `Arc<dyn Error + Send + Sync>` and exposes that error through `source()`. Concrete `create` and `open` functions keep their backend-specific errors.

`Events` becomes non-generic and stores `Arc<dyn EventStore>`. `Events::new(store: impl EventStore)` performs the only erasure. `AcceptError` becomes non-generic and carries `EventStoreError` for store failure.

This removes `S` from `Fava`, `Publications`, `Publication`, `ActingAs`, `WriteAt`, examples, and tests. It also deletes relay's private `Cache`, the proposed `EventAcceptor`, and subscriptions' private `Store`; relay and subscriptions keep an ordinary `Events` clone and call its public operations.

Alternative rejected: add a private `ErasedStore` adapter while retaining the generic public trait. That creates two store contracts. Carrying `S` through six public types is also rejected: no production caller uses the concrete operation error, and the relay/subscription traits prove those callers immediately erase it.

### 4. `Relay`, `RelayPool`, and Fava remain three owners

`fava-relay::Relay` is the stable identity and owner for one relay URL. It owns that relay's connected level, NIP-11 document and fetch lifecycle, WebSocket actor, reconnect state, relay subscriptions, sends, counts, notices, authentication exchange, reply deadlines, stop signal, and task completion. It receives explicit clones of the transport, `Events`, authentication policy, signer, and timeout it uses. Shared handles are dependencies, not facts moved into a new container.

Merely cloning or holding a `Relay` is not connection demand. `Relay::connect()` returns an explicit `RelayConnection` whose lifetime demands the WebSocket connection. A live REQ, count, send, or notice operation also demands it directly and may outlive the `Relay` clone from which it was made. `Relay::connected()` and `Relay::nip11()` therefore expose facts about the individual relay without accidentally keeping its connection open. NIP-11 can fetch over HTTP while no WebSocket demand exists.

`fava-relay-pools::RelayPool` remains a separate crate. It owns a strong URL-to-`Relay` map, returns clones of the same stable `Relay` for a URL, refuses new URLs after shutdown, and stops and awaits every relay it created. Its constructor receives one closure that creates a `Relay` from a URL. The closure captures assembly dependencies; the pool can invoke it but cannot inspect them.

Illustrative assembly:

```rust
let relays = RelayPool::new(move |url| {
    Relay::new(
        url,
        transport.clone(),
        events.clone(),
        authentication.clone(),
        reply_timeout,
    )
});
```

The exact closure, `RelayConnection`, and internal demand types must be validated in an isolated Rust spike before production edits. The spike must prove that getting and observing a relay creates no WebSocket demand, requesting its document fetches NIP-11 without WebSocket demand, explicit connection and live operations do demand and reconnect, operations outlive the `Relay` clone, one stable relay is returned under concurrent same-URL access, and pool shutdown stops all relay work and closes relay observations without a context replacement.

`RelayContext`, `ContextInner`, and their constructors disappear. Their per-URL connection and document facts move to `Relay`; fleet membership and shutdown move to `RelayPool`; assembly remains in Fava. The active `relay-state-without-demand` plan reached the correct outcome through the wrong owner. It must retain demand-free observation by making `Relay` non-demanding, not by moving individual-relay facts onto the pool.

Alternatives rejected:

- putting connection or NIP-11 state on `RelayPool`: confuses the door used to find a relay with the individual relay that owns the fact;
- keeping `Relay` itself as connection demand: conflates stable relay identity with mutable connection use and forces unrelated observations onto the pool;
- retaining only weak relays in the pool: recreates one relay's identity and live values after demand ends;
- moving `RelayPool` into `fava-relay`: pooling and protocol execution are separate concerns;
- passing a parent `Fava` reference: creates a crate cycle and lets relay code inspect unrelated app state;
- keeping `RelayContext` as a dependency bag: shared lifetime is not ownership;
- making `Relay` generic over the store: leaks storage through the network surface.

#### Isolated Rust ownership spike (accepted)

An isolated standard-library-only crate compiled and ran five lifecycle tests before
production edits. The accepted type shape was:

- non-generic `Events { store: Arc<dyn EventStore> }`;
- cloneable `Relay(Arc<RelayInner>)` as stable identity, with its own URL,
  observations, stop state, task/demand accounting, and explicitly supplied
  dependencies;
- `RelayConnection` and each live REQ/count/send/notice handle owning an internal
  demand guard rather than relying on the originating `Relay` clone;
- `RelayPool { create: Arc<dyn Fn(RelayUrl) -> Relay>, state }`, with a strong map
  and one locked lookup-or-create transition, so concurrent same-URL acquisition
  returns clones of one relay without exposing captured construction dependencies;
- relay shutdown closing its observations, and pool shutdown first refusing new
  acquisition then stopping every retained relay.

`cargo check` passed. `cargo test` passed 5/5 tests proving concurrent stable
identity, non-demanding observation and NIP-11 fetch, explicit plus operation-owned
demand outliving the source clone, per-relay final-demand closure, and fleet
shutdown/observation closure. The temporary spike was then removed.

Rejected by the spike: weak pool entries (identity does not survive zero demand),
pool-owned observations (duplicates individual-relay state), a demanding `Relay`
clone (observation opens a WebSocket), operation handles without their own guard
(work can outlive demand), and any context/dependency bundle between Fava and Relay.

### 5. relay ingress calls `Events` directly

The relay pipeline owns its natural batch until the next EOSE/CLOSED edge or the existing batch cap. Its blocking job calls `Events::accept(events, Source::Relay(url))` directly. It awaits that decision before publishing EOSE, preserving current ordering. `Events` alone calls `EventStore`.

### 6. publication state stores destinations and answers, not deliveries

`PublicationState` becomes conceptually:

```rust
struct PublicationState {
    // existing publication facts
    destinations: BTreeSet<RelayUrl>,
    answers: BTreeMap<RelayUrl, Sent>,
}
```

`Sent` is already the relay's exact `OK` answer: `Accepted { message }` or `Refused { message }`. Publications reuse it instead of defining a second answer enum.

The removed fields are derived:

- an `AcquiredDestination` repeats its set/map key;
- `Delivery.relay` repeats its map key;
- `Delivery.event_id` repeats the publication's one immutable event;
- `Waiting` means a destination has no answer;
- in-flight send execution already lives separately in the runtime `sends` map.

A send task still captures the event id and compares it with the publication's current event before inserting an answer. That guards a late task at the transition boundary without persisting the id once per destination. The first answer wins. Pending work is `destinations - answers.keys()`. Terminality and all-accepted are derived from the same two collections.

The public state exposes destination URLs, relay answers, and lookup of one relay answer. It exposes no delivery record. The retained wire format stores destinations and answers directly. It has no legacy decoder: opening the previous publication layout fails without modifying it, matching current publication-format policy.

Alternative rejected: rename `Delivery`. A new name leaves every duplicated field and inferred state intact.

### 7. active changes are reconciled, not layered blindly

`direct-event-decode` is complete and independent. This change assumes the code already landed by `event-ingest-matching`, but supersedes that change's `Delivery`, generic-error, `Cache`, and proposed `EventAcceptor` design. Its unfinished measurement and repository-cleanup work runs against whichever API is current when executed.

Before application:

- `relay-state-without-demand` must be revised or superseded: retain demand-free observation on stable `Relay` values, remove its pool-level connection/document doors, and add no `RelayContext` replacement;
- `stop-publishing` must derive unanswered work from destinations and answers;
- `scoped-operations` must use non-generic `Fava`, `Events`, and publications;
- `e2e-account-repl` must read destinations and answers rather than delivery records;
- `remove-legacy-destination-reasons` must be abandoned or rewritten for the new publication codec.

None of those changes is implemented or edited by this proposal.

## Risks / Trade-offs

- [A stable non-demanding `Relay` plus explicit connection demand may not prove ergonomic ownership and clean shutdown.] → Compile and exercise the isolated ownership spike first; production edits start only after one shape passes observation, operation-lifetime, connection-demand, and shutdown cases without a context replacement.
- [Erasing store errors removes concrete operation-error types.] → Preserve the original error as `EventStoreError::source`; no production caller currently names or branches on the concrete type.
- [Batch-level facts forbid heterogeneous batches.] → Split them at the caller; current local and relay pipelines already have uniform batches.
- [Known copies perform more cryptography.] → This is required before adding factual provenance. Retained verification and multiplexing diagnostics report its cost; no trust cache is added without measured need.
- [The publication wire format breaks.] → Refuse the old layout without changing it and state the migration cost plainly; do not retain two in-memory models or aliases.
- [Several active plans name removed APIs.] → Reconcile them before application and validate the full OpenSpec set, rather than preserving compatibility paths in code.

## Migration Plan

1. Reconcile the active OpenSpec changes named in decision 7; archive `direct-event-decode` separately when desired.
2. Prove the relay/pool cross-crate ownership and shutdown shape in an isolated Rust spike.
3. Make `EventStore` object-safe and `Events` non-generic; migrate operation errors and remove redundant erasure traits/generics.
4. Add verified event state and transactional retention, then replace `Delivery` with shared batch arguments through stores, `Events`, relays, local acceptance, and tests.
5. Remove `RelayContext`; give each relay its dependencies and lifetime, then switch the separate pool to URL-based relay construction.
6. Replace publication destinations/deliveries with destination and answer collections and change the retained codec.
7. Migrate every caller, example, document, Cargo edge, and Bazel target without aliases.
8. Run store conformance, crate suites, workspace gates, Bazel `//:all`, strict OpenSpec validation, and the retained ingest/multiplexing benchmarks. Compare with the recorded baselines; no arbitrary new threshold is introduced.

Rollback is one source rollback before any new publication-state file is written. After the new publication codec writes state, rollback requires restoring that file from backup because the old code cannot read it.
