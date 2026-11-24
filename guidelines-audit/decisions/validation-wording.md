# The capability notes drop the user's validation qualification

The capability notes say to validate “what the protocol needs … and no more.” Pablo did ask for
strictly necessary checking, then said a limitation can be worthwhile when it makes the design
simpler. The ledger keeps both statements and the constitution carries the later qualification.
The capability summary quotes the first statement and can lead someone to reject any owner-level
check even when it removes a real branch in the design. The separate instruction to ask before
adding defensive safety machinery still applies.
[Capability note](../../docs/notes/wanted-capabilities.md#rules-that-cut-across-every-capability) ·
[Product ledger](../../docs/EXPLICIT_REQUIREMENTS.md#product) ·
[Constitution](../../.specify/memory/constitution.md#iv-build-the-smallest-sound-design) ·
[Repository working rules](../../AGENTS.md#working-with-the-user)

**Advice.** Point to the current rule and keep the examples that explain it. For each proposed
restriction, identify which protocol requirement it serves or which part of the owning design
it makes simpler. Keep a bare desire to defend against callers out of that rationale.
