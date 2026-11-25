---
audit_concern: Responsibility
---

# Live reads cannot turn separate writes into one change

Live reads retry when inputs change during computation. They can still see two stable inputs
from different logical updates if independent producers write one after the other. Put facts
that must change together in one value owned by their producer.

[General promise](../../docs/specs/live-values.md#L445) ·
[Read and retry](../../crates/fava-live/src/derived.rs#L163) ·
[Example with a common input](../../crates/fava-live/src/derived.rs#L305)
