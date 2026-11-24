# Two router crates implement the same relay list editing procedure

**Confirmed duplicate.** `fava-router-app` and `fava-router-fallback` each own a different relay
list. They implement the same `add`, `remove`, `set` and private edit procedure. Both serialize
edits with a dedicated mutex, copy the current set, detect whether membership changed, then
publish the replacement and wake readers. `fava-router-outbox` exposes similarly named edits
but also starts and stops indexer lookups. Its implementation has a distinct reason to exist.
[App relay edits](../../../../crates/routers/app/src/lib.rs#L41-L83) ·
[Fallback relay edits](../../../../crates/routers/fallback/src/lib.rs#L29-L70) ·
[Outbox indexer transitions](../../../../crates/routers/outbox/src/lib.rs#L113-L155) ·
[Shared app-facing rule](../../../../docs/specs/routing.md#L960-L973)

The clone scan also matches parts of the router observation returns. Those lines repeat the
shape of a `RouterWork` response. `fava-router-app` sends every request to its configured relays,
and `fava-router-fallback` only takes work left by earlier routers. Their selection rules do not
belong in one implementation.
[App selection](../../../../crates/routers/app/src/lib.rs#L103-L122) ·
[Fallback selection](../../../../crates/routers/fallback/src/lib.rs#L88-L151)

**Keep or cut.** Give the simple conditional list edit one implementation if it can fit an
existing state primitive without growing the public interface. Leave each router in charge of
its own list and picks. If sharing would require another crate or a broad abstraction, keeping
two small implementations is cheaper than creating a routing-wide abstraction for one set edit.
