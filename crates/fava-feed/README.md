# fava-feed

One live list of events merged from several subscriptions, newest first, with older events loaded
page by page. An app that shows a timeline describes its subscriptions and renders the list;
merging, ordering, de-duplication and paging are the feed's.

```rust
use fava::{Fava, Filter};
use fava_feed::Feed;
use fava_primitives::{KIND_TEXT_NOTE, PublicKey, RelayUrl, Timestamp};

# fn example(fava: &Fava, relay_a: RelayUrl, relay_b: RelayUrl, author: PublicKey) {
let notes = Filter::new().kinds(KIND_TEXT_NOTE).authors(author).limit(20);
let feed = Feed::new([
    fava.subscribe(&notes).only_on_relays([relay_a]),
    fava.subscribe(&notes).only_on_relays([relay_b]),
]);

let events = feed.events();            // Live<Vec<Arc<Event>>>: render this
let relays = feed.relays();            // Live<Vec<RelayPaging>>: where each relay stands
let boundary = feed.boundary();        // Live<Option<Timestamp>>: where the next page starts
feed.row_appeared(Timestamp::now(), 20); // a row showed on screen: pages if it reaches the boundary
feed.load_older(20);                   // "load more": up to 20 older events from the relays at the boundary
# }
```

## Subscriptions

`Feed::new` takes unstarted `fava::SubscribeBuilder`s, the value `Fava::subscribe` returns. Each
builder's chained relay settings and `with_session` decide which relays are asked and as which
session, so builders can read from different relay sets. A builder's filters may be several, and a
`Filter` can change later (a setter, or a field bound to a `Live`): each request follows its
`Filter` handle. The number of filters is fixed when the feed starts.

The feed starts the builders itself, one request per filter. It overrides two settings of a
builder: `groupable(false)` (its requests join no other request, so a relay's `EOSE` is the answer
to that filter alone) and no `accepted_staleness` (a relay skipped for a recent check sends
nothing to page from). Callbacks already on a builder (`on_change`, `on_event_seen`, `on_eose`,
`on_closed`) keep running beside the feed's, on every request the feed makes for it, pages
included. Events already known reach the list before `new` returns. It requires a Tokio runtime.

## The list

`feed.events()` is a `Live<Vec<Arc<Event>>>`.

- Newest `created_at` first; equal times are ordered by event id.
- An event appears once, however many subscriptions and relays supply it.
- A replaced, deleted or expired event leaves the list, as does one a live filter stops
  selecting. A removal does not pull in an older event to fill its place.
- Dropping the feed and every `events()` value ends the feed's subscriptions.

### Keeping a copy of the list

`feed.events()` is the list to read and compose. A holder of a copy that cannot read the whole
list again on each change (a list in another language, say) takes the steps instead:

```rust
use fava_feed::Feed;

# async fn example(feed: &Feed) {
let mut changes = feed.changes();
let mut copy = Vec::new();
loop {
    // Waits, then returns every change since the last call. The first call returns the whole
    // list as insertions.
    for change in changes.next().await {
        change.apply(&mut copy);
    }
}
# }
```

A `FeedChange` lists positions removed (in the list before the step, highest first), inserted
with their events (in the list after it, lowest first) and upgraded in place (in the list after
it). The positions come from the feed's own transitions, so a step costs what changed, not the
length of the list. A `FeedChanges` nobody awaits keeps what it was not given, and keeps the feed
open like `events()`.

### Other orders

The feed orders by time only. To rank otherwise, derive a list from `events()` with the app's own
inputs:

```rust
use std::collections::BTreeMap;
use std::sync::Arc;
use fava_feed::Feed;
use fava_live::Live;
use fava_primitives::{Event, PublicKey};

# fn example(feed: &Feed, closeness: Live<BTreeMap<PublicKey, u32>>) {
let ranked: Live<Vec<Arc<Event>>> = feed.events().zip(&closeness).map(|(events, closeness)| {
    let mut events = events.as_ref().clone();
    events.sort_by_key(|event| std::cmp::Reverse(closeness.get(&event.pubkey).copied()));
    events // stable sort: ties stay newest first
});
# }
```

## Loading older events

`feed.load_older(count)` asks, for each filter of each subscription and each relay at the
boundary (below), for up to `count` events older than the last event that
relay sent before its EOSE on that filter's first request or on an earlier page. Relays send newest
first, so the last one is the oldest. Each relay has its own position, so a relay with a deeper
history is not skipped past by a shallower one, and events the cache holds from the relay for other
reasons do not move it, nor does an old note a relay rebroadcasts after its first request ended.
Events join the list as they arrive.

The boundary is the newest of the relays' positions among the relays that can page now (connected,
answered, not ended). `load_older` asks only those, and `feed.boundary()` is a `Live<Option<Timestamp>>`
of it. Events sort into the list by time wherever that puts them, so the last row may not change
when a page arrives. A view does not compare rows with it: for each row that appears on screen it
calls `feed.row_appeared(row.created_at, page_size)`, and the feed pages when that row is at or
older than the boundary (the boundary moves older with each page while any relay can page). A row
that appears before any relay can page is remembered and compared with the first boundary that
appears, so a list shorter than the screen still pages. `load_older` stays for a "load more" button.

Every filter is its own request, and the feed's requests are never shared with another
subscription's: what a relay sent on a request is the answer to that one filter. The feed takes
the `created_at` of the last verified event the relay sent on the request before its `EOSE`
(`on_event_seen` only hears events `fava-events` kept, and the feed ignores one the request's
filter does not select). A relay whose request asks several filters at once (routing can add a narrowed filter to a relay)
is not paged: the last frame says nothing about the others.

- Pages add up: every call extends what the previous calls loaded.
- A relay that has not reached EOSE on the first request (also after a reconnect) or on its
  previous page is not asked yet. The call is remembered and the page goes out as soon as the relay
  can take it; a later call replaces the remembered count rather than adding to it.
- A filter with `limit: 0` asks for no stored events, so its empty first answer is not the end of
  the relay's history: the first call pages it down from now.
- A page the relay refuses (`CLOSED`: rate limit, auth) is not the end of its history: the next
  call asks it again.
- A relay that repeats its previous page is asked once more one second below it, since a relay can
  cap `limit` below what it holds at that second. When that returns nothing, the relay has no older
  history for the subscription and is not asked again.
- A page's relay request closes once its relay answers with EOSE; a deletion of a paged event
  still reaches the list.
- A page stays until its relay leaves the subscription's requests. When the filters sent to that
  relay change (a live filter change, outbox routing), the page is replaced by one that re-reads
  the cache for its window and keeps the events it held that still match, dropping the rest; a
  page still waiting for its relay is closed, and the next `load_older` pages that relay from its
  cursor. Older events that only the new filter selects and
  only a relay holds are not fetched into the pages already loaded.

## Where each relay stands

`feed.relays()` is a `Live<Vec<RelayPaging>>`: a row per subscription and relay the subscription
asks something of, subscriptions in the order given. It is read beside `events()`,
and it changes when a relay answers, closes, connects or disconnects, and when a page starts or
ends.

| Field | Meaning |
| --- | --- |
| `subscription` | Index in the list given to `Feed::new`. |
| `relay` | The relay. |
| `head_answered` | The relay's `EOSE` arrived on the first request. Without it the relay is not paged yet. |
| `pages` | Pages the relay answered with `EOSE`. |
| `cursor` | The second the next page asks up to; `None` while the relay has not answered, at its end and when it is not paged. |
| `status` | `RelayStatus`, below. |

`RelayStatus` is one of `NotConnected`, `Loading` (the first request or a page is in flight),
`Ready` (the next `load_older` asks it), `Ended` (no older history for the subscription),
`Unpaged` (its request asks several filters), `Closed(message)` (the relay sent `CLOSED` on the
first request or the latest page; a refused page is asked again by the next `load_older`). A subscription with several filters has one row per relay: the oldest cursor, and the status that
needs attention most. `load_older` asks no relay that is `Ended` or `Unpaged`.

## Swift

With the `uniffi` feature the crate projects `Feed` for Swift: `Feed(subscriptions:)` takes the
unstarted builders, `loadOlder(count:)`, `rowAppeared(createdAt:pageSize:)` and `listen(listener:)`, which hands a `FeedListener` the
feed's `FeedChange` steps (positions, as `Feed::changes` returns them) in batches from a task on
the projection runtime; dropping the returned `Listening` stops it and releases the feed. `events()`
is not projected: its snapshot would cross every event on every change. `swift/` holds `FeedRows`,
the main actor's ordered array and the feed it follows: it applies each batch with `remove(at:)`,
`insert(_:at:)` and assignment at the positions Rust gave, and never sorts, deduplicates, filters or
searches. A Rust app sees none of it. See [Swift bindings](../../docs/specs/swift-bindings.md) A5.

```swift
let rows = FeedRows(Feed(subscriptions: [fava.subscribe([filter])]))   // @MainActor @Observable
// In body: List(rows.items) { row in ... row.event ... .onAppear { rows.appeared(row, pageSize: 100) } }
// Read the array: a List over `rows` itself never redraws (A24).
```

## Out of scope

Reposts shown as their target events and list virtualization belong to the app.
