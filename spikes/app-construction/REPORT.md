# App construction erasure spike — completed result

## Result

The requested construction-time erasure is feasible in the spike. One concrete
caller-facing `App` value contains this single existing-owner assembly:

```rust
Fava<ErasedPublicationStore, ErasedEventStore, ErasedClock>
```

`App::new(event_store, publication_store, clock, routers)` accepts any current
`EventStore`, `PublicationStore`, and `Clock`, plus caller-selected `Routers`.
The constructor is generic, but its returned/stored type is always `App`; there
is no backend enum or fixed backend list. Tests construct and exercise
memory/memory, Redb/Redb, Redb-events/memory-publications, and
memory-events/Redb-publications through that same public assembly type.

The three adapters are private and sit at the existing owners' physical
storage/clock boundaries. `Events`, `Publications`, `Subscriptions`, and `Fava`
still own state and execution. The spike adds no cache, mirrored state,
registration table, or task/executor. Existing `Routers` performs its own
already-supported heterogeneous router erasure.

## Actual erasure probes

- The `EventStore` adapter executes the real synchronous generic `transact<T>`
  through a private object-safe call. A test wraps the real
  `MemoryEventStore`, passes a borrowed `&Cell<u8>` as `T`, and captures it in
  the decision closure. `&Cell<u8>` is neither `Send` nor `Sync`; the returned
  reference is the same address and carries the closure's mutation. No async
  conversion or extra bound is introduced.
- A backend error used by both the erased transaction and actual `App`
  construction implements none of `Clone`, `Debug`, `Display`, or
  `std::error::Error`. It crosses the adapter as its original concrete value.
  Tests recover it with `downcast_ref` and verify its native `code` field.
- Separate failing transactions cross the actual adapter and remain
  `EventStoreTransactionError::NotCommitted` and
  `EventStoreTransactionError::Indeterminate`; they are not flattened.
- `StorageError` supplies opaque `Debug`/`Display` for the concrete `App`
  boundary while preserving the native payload for borrowing or owned
  downcast. Its allowed payload remains exactly the production
  `EventStore::Error` bound: `Send + Sync + 'static`.
- `PublicationStore` is also dynamically dispatched, but its production trait
  already fixes failures to `StoreFailure`. The spike cannot preserve a more
  specific publication-backend error that the existing trait has already
  converted.

The transaction technique keeps `T` in a stack slot on the caller side. Only
`Commit(Box<EventStoreMutation>)` versus `NoChange` crosses the object-safe
boundary. It relies on the existing synchronous `EventStore` contract: a
successful transaction evaluates its decision callback exactly once. A
contract-violating third-party store that returns success without evaluating
the callback triggers the adapter's invariant panic.

## Typed query, publication, and routing behavior

- For each of the four store pairings, the integration test subscribes with an
  event-derived `Query<EventId>` filtered by one exact signed event ID, then
  publishes that event through `App`. It follows the public Subscription live
  cursor, rereads complete snapshots after wakes, and gets exactly that typed
  ID with its Events-owned association. Thus Redb Events and both mixed
  directions exercise real writes and typed reads through the adapters rather
  than construction alone.
- `App::publish` delegates to the real `Publications` owner and returns only a
  thin `AppPublication` around its retained handle. The test observes the
  author, `WriteRelays::Routed`, retained publication identity, current state,
  cloneability, change subscription, and reattachment through
  `App::publication`. The wrapper forwards every method on the current
  production `Publication` surface.
- Each pairing supplies a custom router in `Routers`. Its routed publication
  invokes that exact router, retains one route/router state with
  `SupportingWork::Observed`, and reports no route failure.
- The proof intentionally has the router calculate zero destinations. The
  resulting publication has zero acquired destinations and zero delivery
  records, so Fava's delivery attachment has no `send_demand` from which to
  create a relay operation. This demonstrates routing installation/calculation
  without a network write; it does not test transport behavior.

## Exact costs and exposed seams

- Each constructed event store, publication store, and clock gets one `Arc`
  allocation and one dynamic call at each corresponding `read`/`transact`,
  `read`/`commit`, or `now`/`wait_until` boundary. An event transaction also
  invokes the erased decision callback dynamically once.
- Each event-store failure is stored in a `Box<dyn Any + Send + Sync>`. This
  generally means a payload allocation, but Rust need not allocate for a
  zero-sized error value.
- Callers still name and construct their concrete backend values at the
  assembly site. Erasure removes those types from the long-lived `App`, typed
  subscription, and publication-handle types; it is not configuration-based
  discovery.
- `StorageError`, `AppBuildError`, and `AppPublication` are new wrapper surface.
  `StorageError`'s default text contains the payload type, not its native
  message, because the source error need not implement `Display`; callers that
  know the backend may downcast to recover the full value.
- The generic constructor is monomorphized once per store/clock combination,
  although all combinations converge on the same runtime type afterward.
- Only the methods exercised here are wrapped. This is construction and core
  behavior proof, not proof that every existing generic `Fava` operation has a
  satisfactory final app-facing signature.
- Construction must currently occur inside a Tokio runtime because existing
  Fava owners spawn their autonomous tasks during synchronous construction.
  The spike does not change or hide that runtime precondition.

## Verification

```sh
CARGO_HOME="$PWD/spikes/app-construction/.cargo-home" \
  TMPDIR="$PWD/spikes/app-construction/target/tmp" \
  CARGO_TARGET_DIR="$PWD/spikes/app-construction/target" \
  cargo test --locked --manifest-path spikes/app-construction/Cargo.toml

CARGO_HOME="$PWD/spikes/app-construction/.cargo-home" \
  TMPDIR="$PWD/spikes/app-construction/target/tmp" \
  CARGO_TARGET_DIR="$PWD/spikes/app-construction/target" \
  cargo clippy --locked --manifest-path spikes/app-construction/Cargo.toml \
    --all-targets -- -D warnings
```

The final recorded results are four tests passed (three actual-erasure unit
tests and one caller-facing integration test covering all four backend
pairings), plus clean Clippy.

## Lifecycle remains separate and unproved

No completed-result test uses yield, sleep, polling, or reopening. Event and
publication progress is followed only through public wake-only change cursors,
with complete state reread after each wake. The spike only calls the current
synchronous `Fava::shutdown`, whose return still does not acknowledge
background-task completion or backend ownership release. Immediate safe reopen
remains unproved. The first writer's exact failed reopen history is preserved
below, including its yield-based passing workaround; that workaround is not
evidence for a lifecycle guarantee.

---

# Preserved first partial report

# App construction feasibility spike

## Result

Feasible for one concrete construction: `App` privately owns the current
`Fava<RedbPublicationStore, RedbEventStore, SystemClock>` assembly. App callers
create/open by directory, submit the real `PublicationInput`, and retain a
typed `Subscription<T>` or an `AppPublication`; they never name a store, clock,
or erasure adapter.

The wrapper delegates into the existing `Fava`, `Events`, `Subscriptions`, and
`Publications` owners. It creates no mirrored state and no second executor.
`AppPublication` is only a backend-free wrapper around the real retained
`Publication` handle, needed because that current public type carries `P`, `S`,
and `C` in its name. `Subscription<T>` already has no backend parameters, so it
is returned unchanged.

## Contract probes

- The runtime integration test creates the actual `RedbEventStore` and
  `RedbPublicationStore`, creates `Events` and `Publications`, builds the real
  `Fava`, subscribes to a `Query<String>`, durably publishes a signed Nostr
  event, then reopens the two databases and reattaches to the same publication.
- It uses `WriteRelays::Routed` without routing installation. That leaves no
  destination/send demand, so the test contains no relay address, transport
  fixture, or network write.
- The compile-only `BoundsOnlyStore` is expressly not runtime proof. It shows
  `EventStore::Error` accepts a `Send + Sync + 'static` error with no `Clone`,
  `Debug`, or `std::error::Error` implementation.
- A second signature witness calls the actual `RedbEventStore::transact` with a
  borrowed `&Cell<u8>` output. It type-checks a borrowed, non-`Send` output and
  closure capture, and preserves `NotCommitted` versus `Indeterminate` through
  `EventStoreTransactionError` rather than flattening them.

## Public boundary finding

The current direct assembly leaks the implementation choices in these public
signatures:

```rust
Fava<P, S, C>
Fava::publish(...) -> Result<Publication<P, S, C>, PublishError>
Fava::subscribe<T>(...) -> Result<Subscription<T>, S::Error>
```

This spike hides those types only at a new app boundary: `App::subscribe`
returns `AppOpenError`, `App::publish` returns `AppPublication`, and the latter
forwards the actual publication's id/current/condition/change operations. It
does not alter the existing public Fava API or claim that the wrapper is an
approved final API.

## Checks run

```sh
CARGO_HOME="$PWD/spikes/app-construction/.cargo-home" \
  TMPDIR="$PWD/spikes/app-construction/target/tmp" \
  CARGO_TARGET_DIR="$PWD/spikes/app-construction/target" \
  cargo test --manifest-path spikes/app-construction/Cargo.toml

CARGO_HOME="$PWD/spikes/app-construction/.cargo-home" \
  TMPDIR="$PWD/spikes/app-construction/target/tmp" \
  CARGO_TARGET_DIR="$PWD/spikes/app-construction/target" \
  cargo clippy --manifest-path spikes/app-construction/Cargo.toml --all-targets -- -D warnings
```

Both passed: the compile-only transaction/error-bound witness and the real
Redb create/publish/subscribe/reopen integration test.

## Deliberate limits

This does not approve these names, a final lifecycle policy, performance, or a
production migration. It does not prove network delivery, relay authentication,
routing, crash recovery at an interrupted Redb commit, multi-process Redb
contention, or that wrapping every generic Fava operation will remain ergonomic.
It also does not change production construction: the current generic `Fava`
continues to expose its backend and clock types directly.

One lifecycle blocker remains exact: `Fava::shutdown(&self)` is synchronous
and has no completion/ownership-release acknowledgement. An immediate Redb
reopen after dropping `App` failed with `Database already open. Cannot acquire
lock.` The passing test yields once so Fava's existing delivery task can observe
its shutdown signal; this is not a durable reopen-ready guarantee.
