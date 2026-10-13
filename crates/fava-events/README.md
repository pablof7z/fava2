# fava-events

`Events` owns the one combined event selection. Inputs are ordinary
`EventRecord`s; it does not validate or classify them. Readers and observations
use the same selection over direct updates and source-provided records.

Sources remain read-only from this crate's point of view. They select matching
records and provide the supporting bodies, relay facts, deletions, and newer
coordinate versions that let `Events` make one usefulness decision.
