# fava-event-model

Shared event values used by event readers and their sources.

`Event` is one ordinary Nostr event. Its signature is optional while a local
publication waits for signing. `EventRecord` shares that immutable body and
records each relay's known fact: `None` means the relay is an intended
destination; `Some(timestamp)` means the relay has reported the event.

`Source` is the read contract beneath `fava-events`. A source selects matching
records and supplies named bodies, relay facts, deletions, and current
coordinate versions when selection needs them.
