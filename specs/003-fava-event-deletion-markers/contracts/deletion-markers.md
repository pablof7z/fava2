# Proposed Rust contract for deletion markers

## Write

Add one field to `fava_event_model::EventChange`:

```rust
pub mark_deleted: Vec<DeletionTarget>,
```

Both storage traits retain `write(&EventChange)`. Apply the supplied markers and row removals
with the event and coordinate pointer changes from that write. Storage treats the marker list
as authoritative. Observers continue to use `event`, `replaces` and `deletes` for event changes.

For Alice's deletion of event `123` arriving first, `deletes` is empty and `mark_deleted` contains
`DeletionTarget::Id { id: event_123, author: alice }`. For the same deletion arriving after
Alice's event, `deletes` also contains `event_123`.

## Stop

The proposed `EventCache` signature is:

```rust
fn stop(
    &self,
    stopped: &Event,
    restored: Option<&EventWithRelays>,
    unmark: &[DeletionTarget],
);
```

`StoreBackend::stop` takes the same arguments and returns `Result<(), Self::Error>`.
`fava-events` calls it only when the cache holds the event and its confirmed relay set is
empty. Storage removes the stopped row and clears the supplied markers. If the coordinate
pointer names the stopped event, the pointer moves to the supplied version or clears when
`restored` is `None`. [Marker rules](../data-model.md)
