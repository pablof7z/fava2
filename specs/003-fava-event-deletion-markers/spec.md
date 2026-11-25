# Explicit deletion instructions

- **Status** Proposed feature specification
- **Date** 2026-11-25

## Current requirements

- `fava-events` decides which events a deletion removes and which arrivals it suppresses.
  Storage receives those instructions. The user said the cache “doesn't re-apply deletion logic
  based on an incoming deletion event”. [Requirements](../../docs/EXPLICIT_REQUIREMENTS.md#L1761)
- If Alice asks to delete her event and Bob's event, Alice's event is removed or suppressed
  regardless of arrival order. Bob's event remains eligible. A deletion for a coordinate applies
  to the author's own coordinate through the deletion's timestamp. Keep the current version
  removal rule and the late-arrival cutoff. [Event rules](../../docs/specs/events.md#L1243)
- Stopping an unpublished deletion removes its markers. An event confirmed by a relay is kept.
  Removed rows can return through a later arrival. Two deletions sharing one marker can lose the
  shared effect if either is stopped, as accepted in the current design. [Stop rules](../../docs/specs/events.md#L1177)
- The same change type goes to storage and observers. The user's instruction was “one type,
  fold it”. [Fold decision](../../docs/specs/events.md#L1012)

## Acceptance

1. A deletion supplies held row IDs and late-arrival markers separately. The pending cache
   and both backends apply the supplied values without reading the deletion's tags.
2. A pending mark or unmark is visible before its physical write. Completing an older write
   preserves newer pending changes for the same key.
3. Stopping an unconfirmed deletion supplies marker removals. The exact ID marker is removed
   and a coordinate cutoff clears only when its current value matches the supplied cutoff.

The proposed Rust signatures belong to the [contract](contracts/deletion-markers.md).
[Audit finding](../../guidelines-audit/events-and-reading/deletion-rules-travel-with-the-raw-event.md)
