# The capability notes rule out legitimate uses of timers

The capability notes distill Pablo's no-polling rule into “Nothing waits on a timer.” The
product specification distinguishes periodically checking whether another part changed from
waiting for a deadline. The relay specification already uses a debounce deadline to give
several close-together requests one opportunity to share a relay request. Treating every timer
as a violation could remove behavior the user explicitly requested.
[Capability note](../../docs/notes/wanted-capabilities.md#rules-that-cut-across-every-capability) ·
[Product assumption A6](../../docs/specs/product.md#assumptions) ·
[Relay rules and examples](../../docs/specs/relays.md)

**Example.** Asking every second whether a relay is ready is polling. Starting the requested work
when the relay signals readiness is event-driven. Letting a particular request time out once
at its deadline is a separate action.

**Advice.** Point the capability notes at the product rule. Preserve timed behavior with a
reason of its own, and remove loops that wake simply to recheck another owner's state.
