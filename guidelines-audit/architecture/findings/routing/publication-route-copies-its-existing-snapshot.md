# Publication routing copies an event already held as an immutable snapshot

**Confirmed from source.** `fava-publications` already keeps the event as `Arc<Event>`. When
opening a route, it dereferences that shared value and clones the whole `Event`. `fava-routing`
then allocates another `Arc` around the copy. Event content and tags are owned containers, so
this crosses the crate boundary by copying their data as well as the event's fixed fields.
[Stored event](../../../../crates/fava-publications/src/lib.rs#L133-L141) ·
[Copy at route opening](../../../../crates/fava-publications/src/lib.rs#L966-L970) ·
[Routing constructor](../../../../crates/fava-routing/src/lib.rs#L11-L31) ·
[Event fields](../../../../crates/fava-primitives/src/lib.rs#L25-L50) ·
[Tag containers](../../../../crates/fava-primitives/src/tag.rs#L96) ·
[List of tags](../../../../crates/fava-primitives/src/tag.rs#L224)

The route must retain the original event that existed when it opened. Signing already creates a
new event and replaces the publication's `Arc`; it does not mutate any earlier shared event.
Sharing the original pointer therefore preserves the original route snapshot. No allocation or
time impact was measured. [Signing replaces the snapshot](../../../../crates/fava-publications/src/lib.rs#L1112-L1122) ·
[Snapshot rule](../../../../docs/specs/routing.md#L812-L817)

**Keep or cut.** Let the one route constructor accept an existing shared event or an owned
event that becomes shared there. The publication path can pass the shared value it already has.
Keep the ordinary immutable event as the router input. A new event description or a second
constructor adds no behavior.
