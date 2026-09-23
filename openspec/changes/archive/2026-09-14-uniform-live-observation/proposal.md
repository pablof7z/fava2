## Why

an app needs to read what is true and await changes without learning a different observation mechanism for each value. a blanket rename of existing owners cannot supply this: some snapshots are already in memory, while Events reads a fallible store, and cloning an owner into its observer can keep the notification sender alive forever.

## What Changes

- introduce the shared `Value<T>` / `Live<T>` primitive in `fava-live`: one producer sets a current immutable value; readers have independent cursors, `snapshot()`, `changed()` and readable closure state. closing the producer leaves the last value readable without retaining the producer.
- use one shared `Closed` result, not separate closure types in every owner crate. snapshots share immutable values; callers receive no borrowed writer lock. snapshot reads do not consume notifications, so repeated reads of the same revision are legitimate.
- **BREAKING** migrate the existing memory-backed `fava-accounts` snapshot observation to `snapshot()` / `live()` as the first production consumer. preserve selected-key, login, signing and availability behavior; this is not a session-policy redesign. remove that owner's superseded observation entry points and migrate its callers without aliases.
- make work-retaining live views possible without starting a second operation: a view can retain an existing registration, but must not keep a closed producer or its resources alive. query and relay packets own their respective work-handle adaptations.
- narrow this first delivery to the primitive and that real consumer. do not rename every owner, change store APIs, invent a cached successful Events snapshot, or promise that a fallible store read becomes infallible after shutdown. those are not prerequisites for the primitive.

## Capabilities

### New Capabilities

- `live-observation`: independent observation of a current in-memory value, with explicit producer closure, retained final values, coalesced notifications and no polling.

### Modified Capabilities

none. this remains a proposal; it does not update canonical specifications or approve the whole-app cutover.

## Impact

new `crates/fava-live` and its Cargo/Bazel declarations; snapshot updates and observer lifecycle in `crates/fava-accounts/src/lib.rs`; callers of that owner's old observation methods in Fava, publications, subscriptions, tests and examples. direct signing behavior and store formats do not change. no speculative per-owner observer families are added.

the query packet consumes this primitive for reactive inputs and adapts existing query handles. the relay packet uses it for the read/send handles that it creates. pure routing consumes snapshots only. this packet has no implementation prerequisite among those three packets. full store-backed owner observation and whole-Fava shutdown/reopen integration remain outside this bounded delivery.
