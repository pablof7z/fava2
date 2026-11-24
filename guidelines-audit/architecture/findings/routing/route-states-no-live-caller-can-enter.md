# Route transitions guard against states the code cannot enter

**Confirmed from the call graph.** `Registration::start` guards against a second start. Its only
two callers partition registrations under the same lock. A registration opened before install
joins the early-route list and waits. One opened after install sees the installed routers and
starts itself. Installation refuses to run twice. No registration enters both paths.
[Starting guard](../../../../crates/fava-routing/src/lib.rs#L251-L266) ·
[Both callers](../../../../crates/fava-routing/src/lib.rs#L481-L543)

`closed` is set only inside `Registration::drop`. Start retains an `Arc<Registration>` and the
wake loop upgrades a weak reference before refreshing. There is no callable route-close
operation. Consequently `start` and `refresh` cannot see `closed`. The branches that undo
work installation or abort a just-added task in response to `closed` cannot run. Router work
is also installed once and is taken only at drop, so its pointer cannot change during a refresh.
The overlap between two **refreshes** is real and stays guarded by the refresh counter.
[Start, refresh and drop](../../../../crates/fava-routing/src/lib.rs#L251-L404)

**Keep or cut.** Reduce startup and cleanup to the reachable states. Preserve calls and work
destructors outside the transition lock, keep task cancellation at drop, and keep rejection of
an overtaken refresh. Test final handle drop and late router wakes after simplifying. This is
independent of the outbox router retaining the whole library.
[Existing lifetime test](../../../../crates/fava-routing/src/tests.rs#L424-L451) ·
[Separate outbox ownership finding](../../../connections-and-delivery/outbox-keeps-fava-alive.md)
