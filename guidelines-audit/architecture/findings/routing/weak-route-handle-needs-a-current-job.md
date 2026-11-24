# The weak route handle has no current consumer

**Confirmed search result, open purpose.** `Route::downgrade()` returns `WeakRoute` and adds a
weak registration reference to every `Route`. The public README proposes indexing queries
without retaining router work. A tracked-code search for `WeakRoute` and inferred route
handle use found only `fava-routing`'s route-drop test. The actual REPL query index downgrades
its own started query handle. The routing owner's temporary weak queue does not call this
public API and would still work if the public type went away.
[Public handle](../../../../crates/fava-routing/src/lib.rs#L196-L225) ·
[Documented purpose](../../../../crates/fava-routing/README.md#L214-L222) ·
[Test consumer](../../../../crates/fava-routing/src/tests.rs#L424-L451) ·
[REPL query index](../../../../examples/fava-repl/src/query.rs#L281-L305) ·
[Owner queue](../../../../crates/fava-routing/src/lib.rs#L514-L543)

**Keep or cut.** Identify an actual app task that needs to recover a live route without holding
it. If the job exists, exercise it through an app example. If there is no distinct task,
remove the public weak handle and assert the same route-work lifetime in the existing test
using its drop counter. The lack of a caller in this checkout is evidence for checking the
API's purpose, not sufficient reason to delete a library capability.
[Product rule for unused operations](../../../../docs/specs/product.md#L1313-L1315)
