# Two design decisions share the same reference

Six specifications assign two entries the same label within one file. In `fava-publications`,
A44 is both the November 9 decision to expose planned destinations through the event cache and
the November 6 decision to put an in-memory publication store in its own crate. Another
specification sending a reader to A44 does not say which decision it relies on. Unique references
matter here because the project uses them to separate confirmed behavior from an agent's design
choices. [Numbering rule](../../docs/specs/meta/documentation.md#structure-of-a-spec) ·
[Publication assumptions](../../docs/specs/publications.md#assumptions)

| Specification | Reused reference |
| --- | --- |
| [Examples](../../docs/specs/e2e-apps.md#assumptions) | A124 |
| [fava-event-store](../../docs/specs/event-store.md#assumptions) | A36 |
| [fava-events](../../docs/specs/events.md#assumptions) | A28 |
| [fava](../../docs/specs/fava.md#assumptions) | A50 |
| [fava-publications](../../docs/specs/publications.md#assumptions) | A44 |
| [fava-subscriptions](../../docs/specs/subscriptions.md#assumptions) | A28 |

**Advice.** Give each entry a unique label. Examine incoming references by subject before
updating them so no approval is silently attached to a different design.
