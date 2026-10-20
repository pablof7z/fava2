# fava-event-store-memory

One configurable LRU of event records and their associated fava-events-resolved metadata. Clones
share it; eviction forgets retained entries without creating an unbounded history store.
Construct `MemoryStoreBackend::new(NonZeroUsize)` and wrap it in `fava_event_store::EventStore`.

This README describes the target. The current adapter still stores `EventFacts` and scans entries
to retrieve deletion facts and coordinate winners. The target removes that broad exchange; Rust
implementation and exact internal index layout remain to be changed.

Apply additive body and event–relay updates idempotently. Preserve known signatures, permit a
same-ID unsigned-to-signed upgrade, union relays, and keep observed times over intentions. fava-events
supplies coordinate winners and deletion decisions; this adapter stores them without interpreting
Nostr input again.

Targeted indexes resolve retained coordinate ranks and author-scoped deletion metadata without
walking every retained deletion. Indexes follow the same LRU's entry lifetime and capacity;
they are not a second retention cache. Retiring a body may leave associated metadata in an entry
that still counts against that same capacity. No extra user-facing retention policy is added.

An evicted record or metadata entry is unknown to this bounded adapter, not proof about the
network's history. Unlike fava-event-store-sqlite, there is no persistent backing read after eviction. This
retention limitation is distinct from losing only an acceleration entry in a persistent adapter.
An observation may still hold the evicted body and must apply later deletion changes to it.

The surrounding logical cache indexes unflushed input and excludes ephemeral records before any
backend call. This adapter stores no ephemeral body or relay association and needs no separate
ephemeral code. Matching reads, recency and capacity remain this adapter's responsibility.
