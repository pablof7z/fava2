# The owner map gives conflicting accounts of the current library

The boundary guide tells readers that its table describes what the current library builds and
that every connection between parts of the library appears there. Several entries would send a
reader to the wrong place to make a change. One entry even conflicts with a rule further down
the same guide. [What the map claims](../../docs/specs/boundaries.md#L1410) ·
[What the guide says about dependencies](../../docs/specs/boundaries.md#L1469)

| What the table says | What the library does |
| --- | --- |
| The event owner must know nothing about checking incoming events. | The event owner checks relay events before handling them. The same guide says so later. [Table](../../docs/specs/boundaries.md#L1430) · [Rule](../../docs/specs/boundaries.md#L1481) · [Check](../../crates/fava-events/src/lib.rs#L236) |
| Remembering recent checks at a relay is designed and unbuilt. | The subscription owner remembers those checks and can use them to avoid asking a relay again. [Table](../../docs/specs/boundaries.md#L1444) · [Implementation](../../crates/fava-subscriptions/src/lib.rs#L451) · [How subscriptions use that memory](../../crates/fava-subscriptions/src/lib.rs#L542) |
| The list of `fava` dependencies omits `fava-observations`. | `fava` depends on that component and asks it to open the live view for a subscription. [Table](../../docs/specs/boundaries.md#L1445) · [Dependency list](../../crates/fava/Cargo.toml#L17) · [Subscription setup](../../crates/fava/src/lib.rs#L884) |

**Advice.** Keep the guide focused on which part is responsible for each decision. Put planned
changes and gaps alongside the relevant owner. When readers need a list of present dependencies,
point them to the package manifests. That gives readers a place to check what the code connects
today and lets the guide state what the design calls for. [One owner per concern](../../.specify/memory/constitution.md#ii-one-owner-per-concern)
