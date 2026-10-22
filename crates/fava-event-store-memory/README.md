# fava-event-store-memory

One configurable LRU of event records and their associated fava-events-resolved metadata. Clones
share it; eviction forgets retained entries without creating an unbounded history store.
Construct `MemoryStoreBackend::new(NonZeroUsize)` and wrap it in `fava_event_store::EventStore`.

Records, coordinate state and author-qualified deletion markers have direct LRU keys. Each
retained entry counts against the same configured capacity. `latest` and `is_deleted` retrieve
only the requested metadata; they do not walk retained deletion events.

Apply additive event and event–relay updates idempotently. Preserve known signatures, permit a
same-ID unsigned-to-signed upgrade, union relays, and keep observed times over intentions. fava-events
supplies coordinate winners and deletion decisions; this adapter stores them without interpreting
Nostr input again.

Removing an event leaves any separately retained coordinate state and deletion markers intact.
An evicted entry is unknown to this bounded adapter. Matching reads update record recency;
named-ID reads and metadata reads use direct keys.
