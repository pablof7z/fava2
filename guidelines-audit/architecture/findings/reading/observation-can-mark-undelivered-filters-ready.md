# Closing an observation can mark an undelivered filter change as ready

**Source-confirmed interleaving.** An observation exposes the last filters whose changes it
delivered. `refilter` saves its new membership, commits the new filters, then calls the change
callback, which declines to run once `close` has marked the observation closed. Closing also
sets the delivered value to the committed filters without waiting for that callback. A close
between publishing the new filters and calling the callback can therefore advertise that the
new filters were delivered. A client keeping the callback's list still has the old one.
[Delivered value's contract](../../../../crates/fava-observations/src/lib.rs#L219-L233) ·
[Transition and callback order](../../../../crates/fava-observations/src/lib.rs#L309-L326) ·
[Close and callback gates](../../../../crates/fava-observations/src/lib.rs#L370-L401)

`fava` compares the delivered filters to the current input when deciding whether a composed
subscription's membership is current. A false completion marker can therefore misstate readiness
outside this crate. This review established a source ordering and did not control the interleaving
in a runtime test. [Facade readiness](../../../../crates/fava/src/lib.rs#L890-L904)

**Advice.** Keep the meaning of the delivered value tied to completion of the callback. For
closure during a filter transition, preserve the last genuinely delivered value or express that
the pending change never finished. Preserve the ability to close safely from the callback.
