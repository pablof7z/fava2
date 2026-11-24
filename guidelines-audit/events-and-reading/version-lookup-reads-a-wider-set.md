# A lookup for one event address loads other addresses

**Source-confirmed cost and open impact.** An address identifies one stream of versions from one
author. When fava-events stops an unpublished current version, it asks the cache for stored
versions of just that address to find the version to restore. fava-event-store requests every
stored event of that author and event kind with no limit, then discards other addresses in memory.
The targeted result is correct by construction, but the work underneath it can be far larger.
[Restoration path](../../crates/fava-events/src/lib.rs#L313)
[Version lookup](../../crates/fava-event-store/src/lib.rs#L499)
[Targeted store design](../../docs/specs/event-store.md#L1326)

An author with many saved group documents may update just one group, yet undoing that update can
load every saved document of the same type from the author. This is a stop path, with no measured
delay or evidence that it creates the observed paging timeout.

**Advice.** Measure the number of rows read when stopping a version among many addresses. If the
cost matters, use the existing stored filter machinery to narrow the address where it has identical
meaning. Keep the final decision about which prior version to restore in fava-events. This serves
principles II and IV.
