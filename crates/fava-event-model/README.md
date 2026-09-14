# fava-event-model

Shared event-cache values and rules that the `nostr` crate does not provide.

- `Source`, `Delivery`, and `EventRecord` retain where an event was received.
- `deletes` applies NIP-09 deletion authorship, event-id, coordinate, and time
  rules using `nostr`'s parsed tag iterators.
- `Clock`, `SystemClock`, and `ManualClock` provide the one time source shared
  by event ingestion and cache stores.

Storage traits and implementations live in the `fava-event-store*` crates.
