# Events
Events owns the Nostr events that passed accepted-storage verification and the
lifecycle rules for that accepted-owner state. Fava's app-facing event level is
broader: Subscriptions reduces these accepted records together with every Event
retained by Publications.


## Owned state
- events whose id and nonzero signature were verified before accepted storage;
- which relays actually delivered each event;
- the current winner for each replaceable or addressable coordinate;
- same-author deletion records.
A Publication Event remains Publications state whether its signature is all
zero or real. It still enters the common event level immediately as one
`EventRecord` with `Source::Local`; Events does not store it until id and
signature verification succeeds.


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


## Watching accepted-owner state
An Events watch follows accepted events that match some filters. It reads only
the local store and asks no relay. It is an internal input to the common event
level, not the app-facing `Fava::watch`. An indexed matcher files each watch by
ids, authors, kinds, and tag anchors, then runs the full filter predicate only
for candidates; accepting an unrelated event does not scan every watch.
```rust
let (lists, opening) = events.watch(vec![Filter::new().kind(Kind::RelayList)])?;
for record in opening { render(record.event()); }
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

Subscriptions reads accepted-owner state through these watches. Public query,
count, watch and subscribe all read the common level through Subscriptions;
routers use the same public observation path.


## Accepted-owner query reads
`Events::query(filters, sources)` and `Events::count(filters, sources)` answer
NIP-01 filters over visible accepted events.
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
while let Some(Item::Event(record)) = custom.next().await {
    render(&record.event().content);
}
```
Apps receive one `EventRecord` shape through query, watch and subscribe. Unknown
kinds and unrecognized tags are ordinary input. Routers read those same Fava
results, not a private verified-storage door.

`fava.accept(event)` is the direct app-ingress door. It verifies and stores the
event in Events with `Source::Local`. Publishing uses Publications instead:
its retained Event contributes the same trusted local source to the common
level before accepted storage. Relay input contributes only relay sources.


## Reading rules
Protocol decoders take what they understand and ignore malformed or unrelated material. They do not invalidate the surrounding event.
Raw tags and content remain available exactly as accepted. A builder may derive tags when explicitly asked; that does not authorize changing raw tags supplied by the app.


## Does not own
- retained Publication Events or their signing/acceptance progress;
- publication lifecycle;
- the semantic meaning of protocol-specific fields;
- open subscriptions;
- routing;
- delivery outcomes.
