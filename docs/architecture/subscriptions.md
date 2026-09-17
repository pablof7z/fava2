# Subscriptions

A subscription asks for events by filter. It gives the matching events fava
already has, then each event that starts or stops matching. Events come from
the event cache and from the app's own publications that are not signed yet.
Relays add events to the cache. They do not feed a subscription directly.

## Subscribe

```rust
use fava::Item;
use nostr::prelude::{Filter, Kind};

let mut notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(bob))?;
while let Some(item) = notes.next().await {
    match item {
        Item::Event(note) => show(note.id(), note.content()),
        Item::Removed(id) => hide(id),
        Item::RelayAdded { relay, filters } => println!("asked {relay}: {filters:?}"),
        Item::RelayRemoved(relay) => println!("stopped asking {relay}"),
        Item::Eose(relay) => println!("{relay} sent what it had"),
        Item::Closed { relay, message } => println!("{relay} closed: {message}"),
    }
}
```

Say two of Bob's notes are cached, and relay R sends a third, then `EOSE`. The
subscription yields the two cached notes, then the third, then `Eose(R)`.

- The first call to `next` starts with every current match.
- Each event comes once, however many relays send it.
- `Item::Event` also comes when a match changes: Alice's unsigned note becomes
  signed, with the same id.
- `Item::Removed` comes when an event is deleted, is replaced by a newer
  version, or no longer fits the request. Expiration does not produce a
  removal; an expired event is absent when a later watch opens.
- `Eose(R)` comes once R has sent `EOSE` for every REQ this subscription has
  open on R. It comes after every event R sent before that `EOSE`, because R
  stores each event in the cache before it passes the `EOSE` on.
- `Closed` carries the relay's `CLOSED` message. The subscription does not
  ask that relay for that filter again while its request still wants it. If
  the request stops wanting it and later wants it again, it asks again.

`fava.subscribe` takes a `Filter`, a `LiveFilter`, an array or `Vec` of
either, or a `Request`.

## Current results

`subscription.live()` gives the results as a live value:

```rust
let results = notes.live().snapshot();
results.events;                       // every current match, by event id
results.relays[&relay_r].filters;     // the narrowed filters asked on R
results.relays[&relay_r].status;      // WaitingRelay, Asked, Eosed or Closed(message)
results.eose;                         // every routed relay is Eosed or Closed
results.error;                        // the last cache read failure, until a read succeeds
```

`results.events` is an `imbl::OrdMap<EventId, Match>`. Snapshots and readers
share its persistent structure; cloning results does not rebuild the event
map.

`results.relays` lists every relay the current request runs on. Its filters are
the route's narrowed filters, not a reconstruction of the original request.
Status is derived when read from the subscription's open, EOSE and CLOSED facts
plus the relay handle's live connected value. A connection drop makes an old
EOSE stop counting; after reconnect the relay is `Asked` until the re-sent REQ
answers. `results.eose` is false while routing is pending or any listed relay is
waiting or asked. The legacy `RelayReply::eose` and `closed` fields remain as
projections for existing consumers.

## Matches

A `Match` is `Signed(EventRecord)` or
`Unsigned(EventId, Arc<UnsignedEvent>)`. Both give `id()`, `pubkey()`,
`kind()`, `created_at()`, `tags()` and `content()`. A signed match also exposes
the store-recorded local or relay sources through `sources()`; an unsigned
match has none.

An unsigned match is one of the app's publications that Events has not
accepted yet. Publishing sets `created_at` when the input has none, so the
event id is known before signing and stays the same once signed.

- Alice publishes a note while her signer is offline. A subscription to her
  notes yields it as `Unsigned`, with its event id. Once it is signed and
  stored, the subscription yields it as `Signed`, with the same id. No removal
  comes in between.
- Alice, offline, publishes a contact list that adds Dave. A subscription to
  her contact list shows the new unsigned list and no longer shows the stored
  one. The stored list stays in the cache. Only the subscription hides it.
- If signing fails, the subscription yields the removal of the unsigned list,
  and the stored list shows again.
- An unsigned deletion (kind 5) does nothing until it is signed and stored.

## Live filter fields

`ids`, `authors`, `kinds` and single-letter tags can follow a live set:

```rust
use fava::LiveFilter;

let following = fava_follows::follows(&fava, alice)?; // Live<BTreeSet<PublicKey>>
let reactions = fava.subscribe(
    LiveFilter::from(Filter::new().kind(Kind::Reaction)).authors(following),
)?;
```

When Alice follows Dave, the subscription yields Dave's cached reactions and
asks Dave's relays for more. When she unfollows Eve, it yields the removal of
each of Eve's reactions.

- A live field replaces the filter's own value for that field. For a union,
  build the union as a live value.
- Relay destinations and live set fields only add during one routed request's
  lifetime. Removing a value starts a new applied request; old replies cannot
  update the new request's status.
- A filter whose live set is empty matches nothing and opens no REQ.
- A filter's `limit` applies when the cache is read: when the subscription
  opens and when its request changes. Events that arrive later are added
  without a cap.

## Where fava asks and what it admits

```rust
fava.subscribe(Request::new([filter])); // routed defaults
fava.scoped(Scope {
    sources: Sources {
        on_relays: Some(BTreeSet::from([r])),
        ..Default::default()
    },
    ..Default::default()
})?.subscribe(Request::new([filter])); // ask only R
```

`on_relays` decides where Fava asks. `routing: true` lets routers add more.
`exclusive_relays` decides which relay provenance the subscription admits and,
when supplied alone, also becomes `on_relays`. These sets may intentionally
differ: Fava can ask R while admitting matches retained from S. `cache: false`
skips the opening history query but still observes future matching admissions.
`relays: false` opens no REQ. Relay sets are snapshot URLs, not live handles.
Combining resolved `exclusive_relays` with enabled routing is rejected before a
subscription handle exists. `on_relays` plus routing remains valid and asks the
explicit URLs plus router-selected URLs.

`Request::event_references` passes NIP-19 references whose relay hints routers
may use.

## Keeping relays asked

Each subscription has one task. It wakes when a live field, the route or a REQ
changes. It then:

1. routes the request again if its filters changed;
2. works out the (relay, filter) pairs from scoped explicit URLs and, when
   enabled, the route's destinations;
3. opens the REQs it needs;
4. only then closes the REQs it no longer needs;
5. records each relay's `EOSE` and `CLOSED`, and does not reopen a REQ the
   relay closed while the request still wants it.

The stream yields `RelayAdded` with those exact narrowed filters when a relay
joins the request, and `RelayRemoved` when it leaves. Connection-only changes
update the live results without adding stream items.

Say Dave is added to the authors, and the new route adds Dave's write relay D.
The task opens a REQ on D. Then it closes the REQs on relays the new route no
longer uses. A relay whose REQs changed reads as not having sent EOSE until it
sends EOSE for the new REQs.

The REQs yield no events. Events reach the subscription through its cache
watch, as each relay subscription offers them to the event cache.

A growing request does not fetch again what a relay already sent. The relay
handles that: see [relays](relays.md#sharing-reqs).

## Shared cores and readers

Requests with equal closed values share one `Core`, even when their
`Live::fixed` handles were built separately. Requests that share the same open
live handles also share; distinct open live inputs do not. One Core owns one
cache watch, one applied request, relay reply state, the persistent results
map, and every reader queue.

A request change is materialized, its watch is refiltered, and its request
number and results are committed in one Core-lock hold. Relay EOSE/CLOSED
replies carry that number and are ignored when they belong to an older applied
request.

A newly created reader is seeded with every current match and current relay
status. Thereafter its slab and unread-id index keep at most one unread change
per event. Push and pop are O(1); a reader that is already blocked receives a
direct slot, and all of a sync batch's stored wakers are dispatched after the
Core lock is released. Stalled readers keep their own queues and cannot block
acceptance or another reader. Empty queues retain only a small reusable slab
and unread index.

## Mapping events to values

`subscription.flat_map(f)` turns each match into values and keeps the set of
all of them:

```rust
let liked: Live<BTreeSet<EventId>> = my_reactions.flat_map(|reaction| liked_id(reaction));
```

A value stays while at least one current match gives it. Carol and Bob both
reacted `+` to event X. When Carol's reaction stops matching, X stays until
Bob's reaction stops matching too.

For other shapes, map the results: `subscription.live().map(|results| ..)`.
See [fava-live](../../crates/fava-live/README.md).

## Dropping

A subscription lives while the `Subscription`, or any value derived from it,
is held. When the last one is dropped, its task stops, its REQs close and its
route is dropped. A relay's connection closes when nothing else holds that
relay.

`fava.shutdown()` stops every subscription's task. Results stay readable.

## Does not own

- the event cache ([events](events.md));
- publications or signing ([publications](publications.md));
- relay connections ([relays](relays.md));
- router policy ([routing](routing.md)).
