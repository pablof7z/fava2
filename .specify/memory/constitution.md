# fava2 Constitution

## Core Principles

### I. Human Decisions Govern Behavior

The latest applicable decision made or explicitly confirmed by the user MUST govern what the
library does. Treat implementations, interfaces, schemas, tests and agent designs as revisable
proposals and evidence of current behavior. Record agent design choices as assumptions and keep
undecided product questions open.

### II. One Owner per Concern

Each fact, piece of mutable state and decision rule MUST have one owner. The owner controls its
own mutations and makes state transitions explicit. Dependents use the owner's contract and react
to signals. State polling is prohibited. Keep protocol meaning with its protocol owner and keep
shared primitives independent of individual apps and protocol extensions. Keep enough of each
concern inside its owner that its implementation can be replaced without rewriting its dependents.

### III. One Way to Do a Thing

Apps, routers and protocol crates MUST use the same library operation for the same job. Build
flexibility by composing focused primitives. Design the public API from the app builder's point of
view. Give callers control through clear, idiomatic operations. Fix the owning primitive when
callers have to repeat library policy, assemble internals or write workarounds.

### IV. Build the Smallest Sound Design

Choose the design that makes sense if today's requirements had always held. Evaluate how each
addition affects the rest of the library. Keep each concern scoped, make error handling clear and
give every abstraction and layer a concrete job. Prefer less surface and less coupling. Add
validation or limits only where the protocol requires them or where they materially simplify the
owning design. Weigh performance and concurrency when they affect the design.

### V. Prefer Clean Breaks to Technical Debt

fava2 has no external consumers. When a sounder design calls for changing an interface, stored
representation or crate boundary, make the change. Update in-repository callers and remove the
replaced path in the same change. Compatibility shims, aliases and migrations for superseded fava2
implementations are prohibited.

## Product Authority

The [requirements ledger](../../docs/EXPLICIT_REQUIREMENTS.md) records what the user asked for.
The [product rules](../../docs/specs/product.md) and
[ownership boundaries](../../docs/specs/boundaries.md) give the cross-cutting context. Before or
alongside a material change, reconcile the affected spec with current human decisions and document
the design assumptions there. Treat examples as illustrations unless the user explicitly settles
the details they show.

## Design and Review

For a material change, identify the human decision it serves, any visible behavior that changes,
and what each affected owner knows, does, owns and reacts to. Review coupling and complexity.
Verify behavior through the operations real callers use. Requested behavior MUST work by default.
Examples and showcases MUST use the public API an app would use. Fix shortcomings they expose at
the library boundary.

## Governance

Amendments require an explicit human decision. Record the decision, update the affected principles
and advance the version. Use a major bump for incompatible changes or removals, a minor bump for
new or materially expanded principles and a patch bump for wording changes without policy impact.
Review specifications, plans and changes for compliance with the current constitution.

**Version**: 1.0.0 | **Ratified**: 2026-11-24 | **Last Amended**: 2026-11-24
