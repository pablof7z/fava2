# A suggested way to divide work reads like a fixed rule

The product specification says every new requirement takes one of five forms and describes
four reasons to create a crate, a separately built part of the library. It identifies both
lists as agent-written, then gives them the force of rules in the design section. Pablo
asked for clear responsibility, containment and a pragmatic balance in where code belongs.
Attaching a need to existing machinery, or giving two related pieces one home, can be right
even when a reader cannot match it neatly to a listed category.
[Product assumptions A4 and A5](../../docs/specs/product.md#assumptions) ·
[Product design](../../docs/specs/product.md#crates) ·
[User's architecture decisions](../../docs/EXPLICIT_REQUIREMENTS.md#product)

**Advice.** Keep the lists as questions that help a reviewer find misplaced work. Judge the
decision by who must own the rule, what callers need and how much of the library has to change.
Give an actual choice a rationale in its owning specification.
