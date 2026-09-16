# Events
Events own the Nostr events Fava currently accepts as real and the lifecycle rules that determine which remain visible.


## Owned state
- signed events whose id and signature were accepted;
- which relays actually delivered each event;
- the current winner for each replaceable or addressable coordinate;
- same-author deletion records.
An unsigned publication, or a signed one that Events has not accepted, is not an event. It remains publication state. Subscriptions show it as an unsigned match until Events accepts its signed event.


## Event store
Events cannot exist without one `EventStore`. The app supplies it when assembling Fava; there is no hidden default and no second event-ingress path. The store is inside the Events boundary and is not another owner or an app query door. `fava-event-store-sqlite` is the current engine.

The object-safe contract is deliberately narrow: `has_event_id`, `save`,
`query` and `count`. `save` receives an ordered sequence of `VerifiedEvent`
values plus one `Source`, applies every Nostr rule atomically, records that
source, and returns one final `Retention` per input. `query` and `count` return
only currently visible events. Protocol packages cannot add methods, stores
cannot choose event meaning, and Subscriptions cannot query a store directly.

A future engine implements the `EventStore` trait and passes the conformance suite in `fava-event-store/tests/conformance.rs`; nothing else in fava is aware of it.


## Accepting events
`Events::accept(events, source)` accepts a batch with one source and returns
one result per event, in order. Every event which can change storage, add a
source fact, or emit is converted to `VerifiedEvent` before the one store `save`;
watches are notified only after that save succeeds. Relay pipelines pass at
most `MAX_BATCH` events at once. App code uses `fava.accept(event)`, which
supplies a one-event sequence with `Source::Local` to the same path.

1. **Held copy**: if the store already holds an event with that id, verify the
   offered copy before saving it again to record a new source; do not stream it.
2. **Replaceable or addressable**: compare with the best known version of its coordinate. A version that is not newer is ignored. A newer version is verified, saved and streamed together with `Removed` for the version it replaced, sent to watches that could match the old version.
3. **Deletion (kind 5)**: verify, find same-author targets with a store query, save, stream the deletion, then stream `Removed` for each target to watches whose filters match that target.
4. **Other events**: verify, save, stream.
5. **Ephemeral events**: verify, deduplicate from a bounded set of recent ids, stream; never saved.

A bad id or bad signature is the only refusal. Malformed protocol-specific fields remain accepted raw material. Local acceptance (kind 5 aside) creates no relay occurrence.


## Watching the cache
A watch follows the stored events that match some filters. It reads only the local store and asks no relay. An indexed matcher files each watch by ids, authors, kinds, and tag anchors, then runs the full filter predicate only for candidates; accepting an unrelated event does not scan every watch.
```rust
let lists = fava.watch(vec![Filter::new().kind(Kind::RelayList)])?;
let current = lists.current(); // imbl::OrdMap<EventId, EventRecord>
let mut wake = lists.changes();
wake.changed().await?;
let drained = lists.drain();
for change in drained.changes {
    // Change::Added(record) or Change::Removed(id), in delivery order
}
let current = drained.current; // coherent with the drained changes
```
- A watch holds Alice's relay list from Monday. Her list from Tuesday is stored. The watch queues Tuesday's list, then the removal of Monday's.
- A watch holds Alice's list from Tuesday. Her list from Monday arrives late. The watch queues nothing: Monday's list never becomes visible.
- A watched note is deleted by its author's NIP-09 deletion. The watch queues its removal.
- An expired event does not produce a removal on existing watches; later openings exclude expired events.

`Watch::current` and `drain` clone one persistent `OrdMap`; they do not copy all records. The pending queue is net per event since the previous drain. `Watch::refilter` atomically installs new filters, removes records that no longer match, and queries only newly admitted filter regions. Dropping a watch unregisters it. Change updates each candidate watch under its own short lock and waits on no observer.

Subscriptions and the Outbox and RelayHints routers read the cache through watches.


## Query reads
`fava.watch(filters)` opens the watch. `fava.query(filters, sources)` and
`fava.count(filters, sources)` answer NIP-01 filters over visible cached events.
With `Some(sources)`, query keeps only events received from at least one of
those sources; a relay uses this to replay what it already sent to a joining
REQ. Events performs no acquisition. The raw event and every recorded relay
occurrence remain unchanged.

The minimum ordered indexes are:
```text
id                                               → canonical event
created_at, id                                   → visible events
pubkey, created_at, id                           → visible events
kind, created_at, id                             → visible events
single-letter tag name, exact value, created_at, id → visible events
expiration, id                                   → not-yet-expired events
```
An id-constrained filter uses direct lookup to choose candidates. Every filter, including one using ids, then applies its complete predicate. A filter without ids chooses one available ordered family — author, one tag axis, kind or the global time order — and merges its requested values before applying the same complete predicate. `limit` counts accepted matches. Choosing another candidate family may change cost but cannot change results.


## App-facing shape
```rust
let store = SqliteEventStore::create("events.sqlite", Default::default())?;
let events = Events::new(store);
let fava = Fava::new(accounts, events, publications);
let mut custom = fava.subscribe(Filter::new().kind(Kind::Custom(992)))?;
while let Some(Item::Event(event)) = custom.next().await {
    render(event.content());
}
```
Apps receive raw events through `fava.subscribe`. Unknown kinds and unrecognized tags are ordinary input. Routers read cached events through `fava.subscribe` snapshots, not a separate events door.

The cache facade is deliberately small: `fava.accept(event)` for a local
event, `fava.watch(filters)` for a live local view, and `fava.query` /
`fava.count` for point-in-time reads. Sources remain internal to direct relay
batches and publication acceptance; both use the same `Events::accept` path.


## Reading rules
Protocol decoders take what they understand and ignore malformed or unrelated material. They do not invalidate the surrounding event.
Raw tags and content remain available exactly as accepted. A builder may derive tags when explicitly asked; that does not authorize changing raw tags supplied by the app.


## Does not own
- pending publication work, whether unsigned or awaiting Events acceptance;
- publication lifecycle;
- the semantic meaning of protocol-specific fields;
- open subscriptions;
- routing;
- delivery outcomes.
