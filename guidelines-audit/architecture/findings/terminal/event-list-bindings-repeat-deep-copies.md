# Four event-list paths repeat the same payload copy

**Source-confirmed.** The native feed, collected subscription and cache query already hold
events as shared handles. Their terminal projections go through separate implementations that
copy the event payload into a box before creating a script list. Cache query makes this same
conversion for the explicit `.get()` method and for automatic query completion. Each copy
includes event text and tags even when the script only reads the count or one field.
[Feed conversion](../../../../examples/fava-repl/modules/fava_feed/mod.rs#L187-L194) ·
[Subscription conversion](../../../../examples/fava-repl/src/value.rs#L75-L86) ·
[Explicit query result](../../../../examples/fava-repl/modules/fava/mod.rs#L723-L739) ·
[Automatic query result](../../../../examples/fava-repl/src/engine.rs#L1067-L1103)

**Advice.** Give native event lists one terminal conversion. Retain the shared event handle
for read-only use when the representation permits it, and copy only for a call that needs its
own event. Keep the real query, subscription, and feed operations separate. Allocation or
latency cost was not measured.
