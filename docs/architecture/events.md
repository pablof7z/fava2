# Events

Events own the Nostr events Fava currently accepts as real and the lifecycle rules that determine which remain visible.

## Owned state

- signed events whose id and signature were accepted;
- which relays actually delivered each event;
- the current winner for each replaceable or addressable coordinate;
- same-author deletion records;
- expiry.

An unsigned publication, or a signed materialization that Events has not accepted, is not an event. It remains publication state and may contribute a pending projection to subscriptions.

## Transitions

### Accept an event

1. decode it when it arrived in a Nostr envelope;
2. if the id is new, verify its id and Schnorr signature once;
3. record a relay occurrence only when a relay actually delivered it;
4. update replacement, deletion and expiry state in one transaction;
5. advance the Events revision and expose the affected ids and coordinates after commit;
6. emit a change signal only after that state is readable.

A newly signed Publication enters through this same operation before relay delivery or send demand. Events commits independently, then returns acceptance as an effect result to Publications. Local acceptance creates no relay occurrence. Events stores neither the `PublicationId` nor pending-projection eligibility; Subscriptions derives any publication correlation from both owners' public current state.

Seeing a known id again does not repeat Schnorr verification. The bytes may be compared with the accepted event before recording another occurrence. A new relay occurrence for a known id still advances the revision because an exclusive source query may begin matching it.

### Replace a winner

A newer valid version becomes the current winner. Older versions stop appearing in ordinary subscriptions immediately, regardless of arrival order.

### Delete or expire

A same-author deletion prevents its target from returning through a later fetch. Expired events stop appearing. These records are not ordinary cache entries whose eviction could resurrect an event.

## Query reads

Events exposes revisioned snapshots over accepted current state. A snapshot includes the Events revision from which it was read. Subscriptions can then read the affected ids and coordinates after that revision and catch up without treating a notification as truth.

Indexes for id, author, kind, created time, addressable coordinate and arbitrary tag `(name, value)` pairs belong to the Events persistence boundary. They make an accepted query fast; they do not own a second copy of event truth or decide which subscriptions receive an event.

The exact incremental storage API remains implementation-specific. It must support a complete snapshot when attaching now and a bounded way to discover committed changes after a known revision. If retained change descriptions no longer cover an old revision, Subscriptions takes another complete snapshot instead of guessing.

## App-facing shape

```rust
// Illustrative only.
let events = fava.subscribe(
    Query::events().kinds([992]),
);

for item in events.current().result {
    if let EventMatch::Event { event, .. } = item {
        render(event.event());
        show_sources(event.relays());
    }
}
```

Apps receive raw events without protocol registration. Unknown kinds and unrecognized tags are ordinary input.

## Reading rules

Protocol decoders take what they understand and ignore malformed or unrelated material. They do not invalidate the surrounding event.

Raw tags and content remain available exactly as accepted. A builder may derive tags when explicitly asked; that does not authorize changing raw tags supplied by the app.

## Does not own

- pending publication work, whether unsigned or awaiting Events acceptance;
- publication lifecycle or pending-projection eligibility;
- the semantic meaning of protocol-specific fields;
- open subscriptions;
- routing;
- delivery outcomes.
