# The decision ledger missed the ratification

Pablo explicitly stated on November 24 that implementation is experimental, that human decisions
about behavior and high-level architecture govern, and that breaking interfaces is preferable
to technical debt. The constitution records the ruling. The ledger currently gives the older
formulations about existing code and tests, plus requirements from several separate decisions
about compatibility, and says the rationales still stand unreconciled. The ledger's own rules
give it the job of preserving dated human decisions and making current direction clear.
[Constitution](../../.specify/memory/constitution.md#core-principles) ·
[Product decisions](../../docs/EXPLICIT_REQUIREMENTS.md#product) ·
[Ledger rules](../../docs/specs/meta/requirements.md#when-the-user-adds-or-changes-a-requirement)

**Advice.** Add the November 24 wording with its conversation reference. Preserve earlier context
while making clear that current behavior decisions remain authoritative even when their present
implementation is thrown away. Treat the current lack of outside callers as a fact about the
project. Clean design is the broader standard the user stated.

Source for the November 24 decision: DigDig `49126/transcript^11`, person message in Codex
session `01a20d45-c813-7b52-9b46-c68b41c2cb0b`.
