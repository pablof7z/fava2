# Subscription callbacks can run on different threads

The subscription builder says every callback runs on the library's event worker, in one order.
An app can instead receive its first saved results on the thread that opened the subscription.
A later change to the filters can call that same app function from a background task. A newly
received event takes the event worker's path. The app gets the same callback on all three paths.
[Promise](../../crates/fava/src/lib.rs#L600) ·
[Opening and changing a view](../../crates/fava-observations/src/lib.rs#L111) ·
[Callback from the filter change](../../crates/fava-observations/src/lib.rs#L324) ·
[Arrival on the event worker](../../crates/fava-events/src/lib.rs#L191) ·
[Delivery of arrivals](../../crates/fava-observations/src/lib.rs#L210)

For example, opening a live view with saved events can call the app before `start()` returns.
A second view opened later can do the same on a different calling thread. The library runs the
callback with access to the app's async runtime if one was present when the view opened, but that
access does not move the work to one thread. Each observation has its own lock for delivering
changes. A reader who trusts the broader promise could assume the app sees one thread and one
order across its views. [Initial results before return](../../crates/fava/src/lib.rs#L687) ·
[Runtime wrapper](../../crates/fava/src/lib.rs#L873) ·
[Filter change delivery lock](../../crates/fava-observations/src/lib.rs#L256) ·
[Incoming event delivery lock](../../crates/fava-observations/src/lib.rs#L334)

**Advice.** Describe which changes are handled in order within a view, when initial results
arrive, and how a relay's answer is ordered after its events. Remove the single-worker promise
unless the user needs it as part of the app contract. A new delivery queue would cost another
handoff, and the synchronous start guarantee would still need a clear meaning.
[Design and review](../../.specify/memory/constitution.md#design-and-review)
