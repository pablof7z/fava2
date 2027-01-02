# fava-feed

One live list of events merged from several subscriptions, newest first, with older events loaded
page by page. An app that shows a timeline describes its subscriptions and renders the list;
merging, ordering, de-duplication and paging are the feed's.

Sources can be a fixed collection of subscription builders or a lazy keyed description that
adds and removes sources as its input changes. Unchanged sources keep their loaded pages.

```rust,ignore
let feed = Feed::new([notes, articles]);

for event in feed.events().snapshot().iter() {
    println!("{}", event.content);
}
feed.row_appeared(row.created_at, 20); // a visible row may request an older page
feed.load_older(20);                  // an explicit "load more" action
```
## Subscriptions

`Feed::new` takes unstarted `fava::SubscribeBuilder`s or a lazy `fava::SubscriptionSet<K>`. Each
builder's chained relay settings and `with_session` decide which relays are asked and as which
session, so builders can read from different relay sets. A builder's filters may be several, and a
`Filter` can change later (a setter, or a field bound to a `Live`): each request follows its
`Filter` handle. Each source's number of filters is fixed when that source starts. Filter fields
and limits are supplied by the caller.

The feed starts the builders itself, one request per filter. It overrides two settings of a
builder: `groupable(false)` (its requests join no other request, so a relay's `EOSE` is the answer
to that filter alone) and no `accepted_staleness` (a relay skipped for a recent check sends
nothing to page from). Callbacks already on a builder (`on_change`, `on_event_seen`, `on_eose`,
`on_closed`) keep running beside the feed's, on every request the feed makes for it, pages
included. Events already known reach the list before `new` returns. It requires a Tokio runtime.

### Follow a changing source selection

Pass a lazy `SubscriptionSet<K>` as the source input. It describes current keys and an ordinary
builder for each key; the feed starts discovery and owns all resulting heads and pages:

```rust,ignore
let feed = Feed::new(sources);
let events = feed.events();
for event in events.snapshot().iter() {
    println!("{}: {}", event.pubkey, event.content);
}
```

A new key opens its source. An unchanged key retains its subscriptions and paging progress.
Removing a key stops its heads and pages and removes only their event holders: an event remains
while another source or page selects it. Removing the final key's contribution releases that
source. Discovery and each child's explicit relay settings retain their native scopes.

Previously obtained `events()`, `changes()`, `relays()` and `boundary()` values follow source
additions and removals. Cache contents and publication plans keep their own lifetimes.

## The list

`feed.events()` is a `Live<Vec<Arc<Event>>>`.

- Newest `created_at` first; equal times are ordered by event id.
- An event appears once, however many subscriptions and relays supply it.
- A replaced, deleted or expired event leaves the list, as does one a live filter stops
  selecting. A removal does not pull in an older event to fill its place.
- Feed clones, `events()`, `relays()`, `boundary()` and `changes()` retain the feed. Releasing
  their final holder ends discovery, heads and pages.

### Keeping a copy of the list

`feed.events()` is the list to read and compose. A holder of a copy that cannot read the whole
list again on each change (a list in another language, say) takes the steps instead:

```rust,ignore
let mut changes = feed.changes();
let mut copy = Vec::new();
loop {
    // Waits, then returns every change since the last call. The first call returns the whole
    // list as insertions.
    for change in changes.next().await {
        change.apply(&mut copy);
    }
}
```

A `FeedChange` lists positions removed (in the list before the step, highest first), inserted
with their events (in the list after it, lowest first) and upgraded in place (in the list after
it). The positions come from the feed's own transitions, so a step costs what changed, not the
length of the list. A `FeedChanges` nobody awaits keeps what it was not given, and keeps the feed
open like `events()`.

### Other orders

`events()` supplies the live event list for a caller's own ranking or display projection.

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
- While relay work is open, a page stays until its relay leaves the subscription's requests.
  When the filters sent to that
  relay change (a live filter change, outbox routing), the page is replaced by one that re-reads
  the cache for its window and keeps the events it held that still match, dropping the rest; a
  page still waiting for its relay is closed, and the next `load_older` pages that relay from its
  cursor. Older events that only the new filter selects and
  only a relay holds are not fetched into the pages already loaded.
- After `close()`, pages retain their loaded windows and follow the observation's current
  effective filters. Locally available events can still enter or leave those windows as the
  inputs change.

## Where each relay stands

`feed.relays()` is a `Live<Vec<RelayPaging>>`: a row per subscription and relay the subscription
asks something of, sources in stable index order. It is read beside `events()`,
and it changes when a relay answers, closes, connects or disconnects, and when a page starts or
ends.

| Field | Meaning |
| --- | --- |
| `subscription` | Fixed inputs use their original position; dynamic inputs get a stable index when the source joins. |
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

```rust,ignore
for row in feed.relays().snapshot().iter() {
    println!("{}: {:?}, next {:?}", row.relay, row.status, row.cursor);
}
println!("next page boundary: {:?}", feed.boundary().snapshot());
```

## Close relay work or stop the feed

`close()` releases discovery, head and page relay demand. Their observations keep following
locally available events; a source discovered later starts with relay work closed too.
`stop()` ends discovery and all observations and retains the last list. Paging calls after
either operation do nothing. Both operations are idempotent; `stop()` also works after `close()`.

```rust,ignore
feed.close();
println!("still available: {} events", feed.events().snapshot().len());
feed.stop();
```

## Swift

With the `uniffi` feature the crate projects `Feed` for Swift: `Feed(subscriptions:)` takes the
unstarted builders, `loadOlder(count:)`, `rowAppeared(createdAt:pageSize:)` and `listen(listener:)`, which hands a `FeedListener` the
feed's `FeedChange` steps (positions, as `Feed::changes` returns them) in batches from a task on
the projection runtime; dropping the returned `Listening` stops it and releases the feed. `events()`
is not projected: its snapshot would cross every event on every change. `swift/` holds `FeedRows`,
the main actor's ordered array and the feed it follows: it applies each batch with `remove(at:)`,
`insert(_:at:)` and assignment at the positions Rust gave, and never sorts, deduplicates, filters or
searches. A Rust app sees none of it. See [Swift bindings](../../docs/specs/swift-bindings.md) A5.

`feed.relays()` gives the same live read and paging progress. A row's `headAnswered` means
that relay sent its initial EOSE, so an empty event list can show an empty state once that
answer arrives. A row also carries the currently selected relay's status, page count and cursor.

```swift
let rows = FeedRows(Feed(subscriptions: [fava.subscribe([filter])]))   // @MainActor @Observable
// In body: List(rows.items) { row in ... row.event ... .onAppear { rows.appeared(row, pageSize: 100) } }
// Read the array: a List over `rows` itself never redraws (A24).
```
