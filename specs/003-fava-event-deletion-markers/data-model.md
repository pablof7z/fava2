# Deletion marker data model

## Shared values

| Value | Fields | Meaning |
|---|---|---|
| `EventChange.deletes` | `Vec<EventId>` | Resolved rows to remove now. Observers also use these IDs for retractions. |
| `EventChange.mark_deleted` | `Vec<DeletionTarget>` | Markers to record for later admission checks. Empty for ordinary changes. |
| `DeletionTarget::Id` | `id: EventId`, `author: PublicKey` | Reject a later arrival matching both fields. |
| `DeletionTarget::Coordinate` | `coordinate: Coordinate`, `before: Timestamp` | Reject arrivals on this coordinate at or before the cutoff. |
| Stop `unmark` | `&[DeletionTarget]` | Clear exact ID markers and matching coordinate cutoffs. The queued stop owns a copy. |

`fava-events` sets the ID marker's author to the deletion's author, checks a held ID's author
before removing it, and accepts coordinate tags belonging to the deletion's author. It removes
the current version of a covered coordinate when that version is at or before the cutoff.
The marker can exist without a held row. [Event rules](../../docs/specs/events.md#L1243)

## State transitions

| Instruction | Effect |
|---|---|
| Mark ID | Set the marker at the ID and author key. |
| Mark coordinate | Set the cutoff to the greater of its current value and the supplied cutoff. |
| Unmark ID | Remove the marker at the ID and author key. |
| Unmark coordinate | Clear the cutoff when it equals the supplied value. |

The pending cache applies these transitions in write order. A pending ID unmark hides a
persisted ID marker. A completion retires only that write's pending operations.
The removal of a marker lets matching events return on a later arrival. It never restores a
previously removed row. The existing coordinate pointer restoration operates on the stopped
version and is independent of marker removal.
