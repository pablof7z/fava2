# The main terminal example uses a removed operation

The app spec presents a sample terminal session and shows the output it should print. The sample
calls `Fava.scoped`, which the current terminal does not expose. At `8779e084`, the built terminal
stopped on that exact line with “`Fava` has no method `scoped`” after an in-memory setup. It did not
reach the later publication or contact a relay. The real account publication example already
uses the current way to choose a relay and start a publication.
[Session in the spec](../../docs/specs/e2e-apps.md#L3475)
[Supported publication operation](../../examples/fava-repl/modules/fava/mod.rs#L591)
[Runnable account publication demonstration](../../examples/fava-repl/showcase/account-publish/account-publish.fava)

**Advice.** Link the app spec to the runnable session, or take its sample from lines that are
already checked. Retire the old instructions without adding back the removed call. Principles III
and V apply to the path readers learn as well as the path the code exposes.
