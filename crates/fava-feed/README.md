# fava-feed

One live list of events merged from several sources, newest first, with older events loaded page
by page. An app that shows a timeline gives it the sources and renders the list; merging,
ordering, de-duplication and paging are the feed's.

```rust
use fava::Scoped;
use fava_feed::{Feed, Source};
use fava_primitives::{Filter, Kind, PublicKey};

# fn example(on_a: &Scoped, on_b: &Scoped, author: PublicKey) {
let notes = Filter::new().kind(Kind::TEXT_NOTE).author(author).limit(20);
let feed = Feed::new([Source::new(on_a, notes.clone()), Source::new(on_b, notes)]);

let events = feed.events();            // Live<Vec<Arc<Event>>>: render this
feed.load_older(20);                   // "load more": up to 20 older events per relay
# }
```

## Sources

A `Source` is a `Scoped` handle plus filters. The handle decides which relays are asked and as
which account, so sources can read from different relay sets. Filters that share a scope belong in
one source as a list. Filters may be live (`FilterInput::live`): the source opens a request for a
filter that appears and ends the one of a filter that goes.

`Feed::new` opens every filter of every source with `Scoped::subscribe`, ungrouped
(`groupable(false)`). Events already known reach the list before it returns. It requires a Tokio
runtime.

## The list

`feed.events()` is a `Live<Vec<Arc<Event>>>`.

- Newest `created_at` first; equal times are ordered by event id.
- An event appears once, however many sources and relays supply it.
- A replaced, deleted or expired event leaves the list, as does one a live filter stops
  selecting. A removal does not pull in an older event to fill its place.
- Dropping the feed and every `events()` value ends the feed's subscriptions.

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

`feed.load_older(count)` asks, for each filter of each source and each relay the source currently
asks something of, for up to `count` events older than the last event that relay sent before its
EOSE on that filter's first request or on an earlier page. Relays send newest first, so the last
one is the oldest. Each relay has its own position, so a relay with a deeper history is not skipped
past by a shallower one, and events the cache holds from the relay for other reasons do not move
it, nor does an old note a relay rebroadcasts after its first request ended. Events join the list
as they arrive.

Every filter of a source is its own request, and the feed's requests are never shared with another
subscription's: what a relay sent on a request is the answer to that one filter. The feed finds the
last event in its own list; when the last one was rejected or deleted it takes the one before. A
relay whose request asks several filters at once (routing can add a narrowed filter to a relay)
is not paged: the last frame says nothing about the others.

- Pages add up: every call extends what the previous calls loaded.
- A relay that has not reached EOSE on the source's first request (also after a reconnect) or on
  its previous page is not asked yet. The call is remembered and the page goes out as soon as the
  relay can take it; a later call replaces the remembered count rather than adding to it.
- A page the relay refuses (`CLOSED`: rate limit, auth) is not the end of its history: the next
  call asks it again.
- A relay that repeats its previous page is asked once more one second below it, since a relay can
  cap `limit` below what it holds at that second. When that returns nothing, the relay has no older
  history for the source and is not asked again.
- A page's relay request closes once its relay answers with EOSE; a deletion of a paged event
  still reaches the list.
- A page stays until its relay leaves the source's requests or the filters sent to that relay
  change (a live filter change, outbox routing). The list then shows what the new filters select,
  and the next `load_older` pages that relay from there. A request set again unchanged drops
  nothing.
- The feed stops asking a relay at the end of its history but does not report it to the app.

## Out of scope

Reposts shown as their target events, end-of-history detection and list virtualization belong to
the app.
