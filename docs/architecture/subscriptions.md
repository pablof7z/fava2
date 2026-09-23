# Subscriptions

A subscription asks for events by filter. It gives the matching records Fava
already has, then each record that starts, changes or stops matching. One event
level combines accepted Events with every Event retained by Publications.
Relays add verified events to Events; they do not feed a subscription directly.

The four public observations differ only in lifetime and network work:

- `query(filters)` opens the level without relay demand, reads current records,
  then drops it;
- `count(filters)` does the same after removing filter limits;
- `watch(request)` retains a `Subscription` but disables both relay work and
  routing, regardless of the current Scope;
- `subscribe(request)` retains the same level plus its resolved route and relay
  demand.

All four apply the same source admission, filtering, replacement, deletion,
expiry, ordering and limits (except count's deliberate limit removal).

## Subscribe

```rust
use fava::Item;
use nostr::prelude::{Filter, Kind};

let mut notes = fava.subscribe(Filter::new().kind(Kind::TextNote).author(bob))?;
while let Some(item) = notes.next().await {
    match item {
        Item::Event(note) => show(note.event().id, &note.event().content),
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

- The first call to `next` starts with every current record.
- Each event comes once, however many relays send it.
- `Item::Event` also comes when a record changes: Alice's local note replaces
  its all-zero signature with a real signature, with the same id.
- `Item::Removed` comes when an event is deleted, is replaced by a newer
  version, expires, or no longer fits the request.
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
results.events;                       // every current EventRecord, by event id
results.relays[&relay_r].filters;     // the narrowed filters asked on R
results.relays[&relay_r].status;      // WaitingRelay, Asked, Eosed or Closed(message)
results.eose;                         // every routed relay is Eosed or Closed
results.error;                        // the last cache read failure, until a read succeeds
```

`results.events` is an `imbl::OrdMap<EventId, EventRecord>`. Snapshots and readers
share its persistent structure; cloning results does not rebuild the event
map.

`results.relays` lists every relay the subscription currently holds a REQ on.
Its filters are the route's narrowed filters, not a reconstruction of the
original request. A relay's status is the fold of the states of the REQs the
subscription holds there, read from each REQ itself: `Closed` when none of
them is open, `Eosed` when every open one is, `WaitingRelay` when every open
one has not been written on the relay's current connection, `Asked`
otherwise. A connection drop makes the relay `WaitingRelay` until its REQs are
written again on the reconnected relay, then `Asked` until they answer.
While the held demand has not yet caught up with the current request, a
relay's `Eosed` or `Closed` state answers the previous request and is not
shown; `results.eose` is false for the same reason, and once any listed relay
is `WaitingRelay` or `Asked`. The legacy `RelayReply::eose` and `closed`
fields remain as projections for existing consumers.

## One result shape

Every result is an `EventRecord`: one `Event` and the set of sources that
contribute it. A retained publication contributes trusted `Source::Local` for
its whole retained lifetime. A direct `fava.accept` contributes the same local
source only after verification; relay acceptance contributes
`Source::Relay(url)`.

Publishing fixes the author, `created_at` and id at admission. A builder is
represented by an Event whose Schnorr signature is all zero until signing
succeeds. That signature means signing remains; it is not proof accepted by
storage or relays. The common level still applies ordinary Nostr replacement,
deletion, expiry, ordering and filtering immediately:

- Alice publishes a note while her signer is unavailable. Every observation
  yields one local `EventRecord` with its final id and all-zero signature.
- Alice publishes a newer contact list. It immediately displaces the older
  coordinate winner; signing changes only the signature.
- Alice publishes an applicable NIP-09 deletion. Its deletion effect applies
  immediately, before signing or accepted storage.
- Signing failure, accepted-storage failure, terminal delivery and stop change
  Publication progress but do not remove the retained local record or reveal
  an older coordinate version.
- If Events retains the same id, its verified Event body wins and the sources
  unite in one record. There is no removal or second result during that change.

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
- A filter's `limit` applies to every reduction, so the retained current level
  stays equal to a fresh query as events enter, leave or change.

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
differ: Fava can ask R while admitting records retained from S. `cache: false`
omits accepted caller-result history but retains local Publication records and
the accepted support needed to apply replacement and deletion correctly.
Exclusive relay admission omits a local-only record, but admits that same id
once its united sources include an allowed relay.
`relays: false` opens no REQ. Relay sets are snapshot URLs, not live handles.
Combining resolved `exclusive_relays` with enabled routing is rejected before a
subscription handle exists. `on_relays` plus routing remains valid and asks the
explicit URLs plus router-selected URLs.

`Request::event_references` passes NIP-19 references whose relay hints routers
may use.

## Keeping relays asked

A subscription's relay work is exactly the demand it holds: one route for its
applied request, and one REQ per (relay, filter) pair that request wants.
Holding the handle is the demand; dropping it releases it. Each subscription
has one task that reconciles that demand. It wakes when a live field, the
route or a held REQ's own state changes. Each pass:

1. routes the request again if its filters changed, reusing the route when
   they did not;
2. works out the (relay, filter) pairs from scoped explicit URLs and, when
   enabled, the route's destinations;
3. holds every REQ that request wants - moving one already held, taking a new
   one otherwise - before releasing one no longer wanted, with no window
   between the two and no timer;
4. a REQ both the old and new request want is kept, never released and
   retaken.

A relay's status and a REQ's `EOSE`/`CLOSED` are never mirrored: they are read
from the REQ itself when results are read, and the stream's `RelayAdded`,
`RelayRemoved`, `Eose` and `Closed` items are the changes between the relay
results last reported and the current ones. The stream yields `RelayAdded`
with those exact narrowed filters when a relay joins the request, and
`RelayRemoved` when it leaves; a relay whose filters changed but is still
asked yields neither. A REQ the relay closed is not reopened while the
request still wants it.

Say Dave is added to the authors, and the new route adds Dave's write relay D.
The task holds a REQ on D before releasing the REQs on relays the new route no
longer uses. A relay whose REQs changed reads as not having sent EOSE until it
sends EOSE for the new REQs.

The REQs yield no events directly. Relay input reaches the level only after
Events verifies and accepts it. Publications contributes its retained Event
directly to the same reduction.

A growing request does not fetch again what a relay already sent. The relay
handles that: see [relays](relays.md#sharing-reqs).

## Shared cores and readers

Requests with equal closed values share one `Core` only when they use the same
Events and Publications owners, even when their `Live::fixed` handles were
built separately. Requests that share the same open live handles also share;
distinct open live inputs do not. One Core owns accepted-owner watches, the
Publications owner edge, one applied request, the held relay demand, the
persistent results map, and every reader queue.

A request change is materialized, its watch is refiltered, and its request
number and results are committed in one Core-lock hold. Held demand carries
the request number it was built for; a REQ released because the request
changed is no longer read, so it cannot affect results even if its relay
answers afterward.

A newly created reader is seeded with every current record and current relay
status. Thereafter its slab and unread-id index keep at most one unread change
per event. Push and pop are O(1); a reader that is already blocked receives a
direct slot, and all of a sync batch's stored wakers are dispatched after the
Core lock is released. Stalled readers keep their own queues and cannot block
acceptance or another reader. Empty queues retain only a small reusable slab
and unread index.

## Mapping events to values

`subscription.flat_map(f)` turns each `EventRecord` into values and keeps the set of
all of them:

```rust
let liked: Live<BTreeSet<EventId>> = my_reactions.flat_map(|reaction| liked_id(reaction));
```

A value stays while at least one current record gives it. Carol and Bob both
reacted `+` to event X. When Carol's reaction stops matching, X stays until
Bob's reaction stops matching too.

For other shapes, map the results: `subscription.live().map(|results| ..)`.
See [fava-live](../../crates/fava-live/README.md).

## Dropping

A subscription lives while the `Subscription`, or any value derived from it,
is held. Release is the held demand's own drop: when the last one is dropped,
its REQs close and its route drops immediately, without waiting for the
network task to notice and exit. A relay's connection closes when nothing else
holds that relay.

`fava.shutdown()` stops every subscription's task. Results stay readable.

## Does not own

- accepted-event storage ([events](events.md));
- publications or signing ([publications](publications.md));
- relay connections ([relays](relays.md));
- router policy ([routing](routing.md)).
