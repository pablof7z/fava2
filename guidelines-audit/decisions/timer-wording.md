---
audit_concern: Documentation
---

# The capability notes rule out legitimate uses of timers

The capability notes say nothing waits on a timer. The code distinguishes polling another
owner’s state from deadlines such as reconnects and request debounce. Use the existing
distinction so a ban on polling does not remove real deadlines.

[Capability note](../../docs/notes/wanted-capabilities.md#rules-that-cut-across-every-capability) ·
[Product assumption A6](../../docs/specs/product.md#assumptions) ·
[Relay rules and examples](../../docs/specs/relays.md)
