# Router lookup runs the caller's clone code under the routing lock

**Confirmed from source.** `FavaRouting::router::<R>()` finds the installed instance and calls
the router's `Clone` implementation while still holding the routing owner's mutex. Router types
can be supplied by an app. Nothing in `Router + Clone` restricts cloning to copying a handle. If
cloning calls back into route creation or another router lookup, the second operation attempts
to acquire the same mutex. A panic in the clone also leaves the mutex poisoned. The built-in
routers use derived handle clones, and this audit found no such call in their clone paths.
[Lookup](../../../../crates/fava-routing/src/lib.rs#L502-L513) ·
[Ordinary app entry](../../../../crates/fava/src/lib.rs#L239-L245) ·
[Custom router recipe](../../../../docs/specs/routing.md#L999-L1017) ·
[Built-in handles](../../../../crates/routers/app/src/lib.rs#L15-L23)

**Keep or cut.** Keep the type lookup and ordered first match. Retain the matching shared
pointer under the lock, then run the router's clone after releasing it. The implementation
already keeps `Router::open`, `RouterWork::routes` and `RouterWork::changes` outside this lock.
This extends the same boundary to one remaining call into user-owned behavior. No deadlock
was reproduced in a built-in router.
[Ordered lookup tests](../../../../crates/fava-routing/src/tests.rs#L526-L553) ·
[Existing lock boundary](../../../../crates/fava-routing/src/lib.rs#L251-L273)
