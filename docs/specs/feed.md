# fava-feed

One live list of events merged from several sources, newest first, with older events loaded on
demand: the `fava-feed` crate. It sits above [fava](fava.md)'s `Scoped::subscribe`.

## Requested

The 2026-10-29 and 2026-10-30 requests are in the Claude Code session
`89a853ce-9fc3-4a75-987e-b08ed884e637`; exact UTC times are unavailable.

> I want to introduce a fava-feed that is a wrapper to consult a feed of events; what I would imagine is that it handles stuff like pagination, sorting algorithms and stuff like that, but I'm not sure how to design it, like say if I have an app that shows a list of events given a bunch of different subscriptions

2026-10-29. The user's first statement of the crate. This changes the 2026-09-07 10:12 ruling
below that pagination is out of scope. "I'm not sure how to design it" leaves the design to the
agents.

> would it make sense to sort via a closure?

2026-10-29. A question. An agent answered that sorting other than by time is the app's, through
`fava-live`'s `zip` and `map` over the feed's events and the app's own rank input, so `Feed` takes
no closure; the user then asked for the build (below).

> build it, implement it, test it, document it, add a repl widget for it, ensure the DSL of fava-feed is good, ergonomic, and makes sense

2026-10-30. After an agent proposed the design in Design below (sources, merged list, per-relay
older pages, app-side sorting) and the user did not change it.

> the fava-relay ReqProgress::oldest_created_at is a hack specific for this particular case

2026-11-02, Claude Code session (exact id and UTC time unavailable). This changes the 2026-10-30
design that paged each relay from `ReqProgress::oldest_created_at`: the field is removed and the
feed keeps its own cursor (A4).

> fava-feed should proviade a "don't group me with other subsciptions" and that's it, something like subscribe(....).groupable(false) -- so fava-feed is never "late-joining"

2026-11-02, same session. The feed's heads and pages are `groupable(false)` (A3).

> fava-feed doen't need to look up each event to gets its time; only the last event before eose (relays respond in chronological order), then it should just query by its id which should be very fast (O(1), right?)

2026-11-02, same session. A4.

> let's KISS; no special treatment for late joiners; they get EOSE immediately

2026-11-02, same session. [fava-relay and fava-relay-pools](relays.md) A46; the feed's requests never join (A3).

> no more questions; any gaps solve them and implement, cleanly and completely and comprehensively ... don't let bikeshedding creep in, use common sense

2026-11-02, same session.

> couldn't it just take subscriptions? like Feed::new([ fava.subscribe(<filter>), fava.scoped(....).subscribe(<filter>) ])

2026-11-02, same session. A1; `Source` is deleted. The same day the user asked for each relay's
paging state to be readable (A17) and shown in the REPL ([End-to-end apps](e2e-apps.md) A92).

> let filter = Filter::new().kinds(1).authors(current_account_follows)
> let feed = Feed:new([fava.subscribe(filter)])
>
> and later do
>
> filter.kinds([1, 30023])
>
> and feed automatically becomes correct?

2026-11-02, Claude Code session; exact id and UTC time unavailable. Part of a question quoted whole
in [fava-observations](observations.md#a-filter-the-app-changes-later). *Adjacent*: the filter is a
handle the app changes later (fava-observations A17); the feed follows it (A20).

> I dont understand the question; you mean empty it? no, it should remove what no longer applies and add what does apply I guess

2026-11-02, same session. An agent asked whether a filter change should reset the feed. This
changes A3 and A9, under which a changed filter ended its head and its pages. A20.

### Earlier statements that bear on the feed

> ah what we can do is aggregate two queries into a single feed I guess?
>
> feed = [ Query....from_relays([relay1]), Query.....from_relays([relay2])]

2026-08-24 14:43, Pi session `01a03010-045c-7aeb-b3c1-9c0876893281`. Idea, not settled then. A
`Feed` over several subscription builders is the form it takes (A1).

> 3. pagination => out of scope

2026-09-07 10:12, Pi session `01a07702-4d7e-749b-8a2d-d4933d976e56`. Changed by the 2026-10-29
request above.

> the concept of timeline item existing in the nmp core sounds completely incorrect - "timeline" is a concept that should live in a higher level... not the kernel... don'g we have an nmp-feed for this kind of thing?

2026-06-03 11:08, Claude Code session `7f143c67-6e46-424a-90a8-5bf844947fee`. A feed is a layer
above the kernel, not part of it ([Boundaries](boundaries.md)).

> I think perspective changes should reset the window (i.e. if I block someone events from that person should immediately be removed from my feed)

2026-06-19 21:40, Codex session `019ee178-1236-7913-a1e2-b49605f895a5` (quoted in
[wanted capabilities](../notes/wanted-capabilities.md)). The parenthesis says what "reset" meant:
what no longer applies leaves at once. The 2026-11-02 answer above says the same and rules out
emptying the feed; the two agree (A20).

> I don’t want REQ merging after they’ve been executed!!!! They only get into a single REQ when they are accumulating before they get executed (a few millisecond debounce) I think this is the 5th I say this. Why does this fucking shit keep coming up??! Once a subscription fucking executed IT IS NOT DUCKING REPLACED!!!! MAN YOU LOVE ADDING COMPLEXITY FOR NO REASON!!!!

2026-09-14 12:03, Claude Code session `97395c6d-5eb9-4ed6-93da-b471ebd4b3a2`. A page cannot move
a sent REQ's `until`; each page is a further subscription.

> "an observation shows the newest 20 events; one is deleted; it needs to fetch number 21" => No, just leave it at 19. Just because we had 20 and then one of them is deleted shouldn't trigger adding more to reach the arbitrary 20. YAGNI.

2026-10-19, Codex session `01a152e2-dbce-7a73-b146-84c23b51e04f`; exact UTC time unavailable. A
deletion does not refill the feed.

> of course not!!! a limit:20 means "give me up to 20 stored events", but new events after EOSE continue to arrive!!!! FUCKING OF COURSE! the events that the observer is seeded with from events we already had when the observation started should respect that limit that was provided, but, as new events come in, the observe OF COURSE receives them and grows past fucking 20!!!!!

2026-10-21, Codex session `01a14f98-82bf-78e0-abf7-9700003421cc`; exact UTC time unavailable. A
source's `limit` bounds its first read only.

Adjacent, stated in [Product](product.md) and [Boundaries](boundaries.md): one way to do a thing
(a feed composes `Scoped::subscribe` and opens no second read path), and no crate that only packs
boilerplate (the feed adds behavior: merging, order, paging).

## Assumptions

- A1. `Feed::new` takes unstarted `fava::SubscribeBuilder`s (the user, 2026-11-02: "couldn't it
  just take subscriptions? like Feed::new([ fava.subscribe(<filter>),
  fava.scoped(....).subscribe(<filter>) ])"). `Source` is deleted. Builders are separate because a
  scope carries the relay set and account, so filters that need different relays are different
  builders, and filters that share a scope are one builder (a `FilterInput` holds several
  filters, each read by a head of its own, A3). This takes the 2026-08-24 idea of a feed of
  per-relay-set queries. The feed reads a builder's filters (`SubscribeBuilder::filter_input`)
  and starts clones of it with one filter (`with_filters`) or pinned to one relay
  (`SubscribeBuilder::scoped`, A5); [fava](fava.md) A27 owns those methods.
- A15. **What the feed overrides on a builder.** `groupable(false)`, because the feed needs each
  relay's `EOSE` to be the answer to its own request (A3), and no `accepted_staleness`
  (`without_accepted_staleness`), because a relay skipped for a recent check sends nothing to
  page from. Both hold for every head and page. Consequently `on_skipped` never runs for the feed
  and `RelayStatus` has no skipped state (the user listed one; the override makes it
  unreachable, and a variant nothing produces is deleted).
- A16. **Hooks a caller put on a builder run for every subscription the feed opens from it**,
  heads and pages alike, beside the feed's own, caller's first. This follows from
  [fava](fava.md) A27 (hooks accumulate). A caller's `on_change` therefore also hears the events
  a page selects, and its `on_eose` and `on_closed` hear a page's relay (the subscription they get
  is the page's, not the head's).
- A17. **`Feed::relays()`: where each relay stands (2026-11-02, the user's per-relay paging
  state).** One `Live<Vec<RelayPaging>>` read beside `events()`: a row per subscription (index in
  the list given to `new`) and relay the subscription asks something of. A row has `relay`,
  `head_answered` (the relay's `EOSE` on the first request, answered for the request's current
  filters, A4), `pages` (pages answered with `EOSE`), `cursor` (the `created_at` the next page asks
  up to, A4; `None` while unanswered, at the end and when unpaged) and `status`:
  `NotConnected`, `Loading` (first request or a page in flight), `Ready`, `Ended` (A8),
  `Unpaged` (A4: a request with several filters) or `Closed(message)`. The facts come from the
  head's `requests()` (relay connection, `ReqProgress` for the `CLOSED` state and `EOSE`) and the
  callbacks the feed already has (head `on_eose`, page `on_eose` and `on_closed`); nothing is
  added to a lower crate. `ReqState` comes from `fava`'s re-export ([fava](fava.md) A11), so
  `fava-feed` does not depend on `fava-relay` ([Boundaries](boundaries.md)).
- A18. A subscription with several filters (several heads) has one row per relay: `head_answered`
  holds when every head's request is answered, `pages` adds up, `cursor` is the oldest, and
  `status` is the one that needs attention most (`Closed`, then `NotConnected`, `Loading`,
  `Ready`, `Unpaged`, `Ended`). A relay shows `Ended` only when every filter's history there has
  ended. Order: subscriptions in the order given, relays sorted by URL within one. `NotConnected`
  wins over a stale `CLOSED` state; a refused page shows `Closed` with its message until a later
  page reaches `EOSE`, and `Loading` while the page asked again is in flight.
- A19. The `Live` changes with the callbacks above and with a watcher on each request's progress
  and relay connection, which no callback reports; the watchers are replaced when `requests()`
  changes and end with the feed. It also changes whenever the list does (a cursor can follow it).
- A2. The list is one `Live<Vec<Arc<Event>>>`: newest `created_at` first, equal times by event id,
  each event once however many sources and pages select it. An event leaves the list when no
  source or page selects it. A removal does not refill the list (the 2026-10-19 ruling).
- A3. (Below, "source" is one builder given to `Feed::new`, A1.) `Feed::new` opens a head per
  filter of each source: a clone of the builder with that one filter (`with_filters`),
  `groupable(false)` (A15) and a callback that feeds the list, so the head's request is its own and
  never joins another reader's, and a page is likewise `groupable(false)`. A head's `EOSE` is
  then always that request's, and the last frame before it is the last the relay sent for that
  filter alone. A head is one entry of the source's `FilterInput`, not one filter value: an entry
  that appears (a computed list grew) gets a head, one that goes ends its head, its pages and the
  events only they selected, and a filter that changes keeps its head (A20). Equal filters stay
  one head, as today. The feed has no other read path and
  keeps, besides who selects which event, only what A4 and A20 need.
- A4. `load_older(count)` runs per head and, in it, per relay of the head's current
  `Subscription::requests()`. A request's cursor is the `created_at` of the last event the relay
  sent on it before its `on_eose` (the user: "only the last event before eose"), taken from
  `on_event_seen` ([Subscriptions](subscriptions.md) A45), which hands the feed the verified
  event itself (2026-11-02, the user: "if on_event_seen won't be called until fava-events has
  processed the event anyway (i.e. we've verified it) we can call the on_event_seen afterwards";
  [Relays](relays.md) A50). The feed reads no list and walks nothing back: an event that was
  rejected, deleted or expired never reaches the hook. It ignores a seen event that the request's
  filter does not select, a valid event the relay sent that proves nothing about how far the
  answer got. The feed keeps one value per open request, the `created_at` of the latest event it
  took, until its `on_eose`; a restart of the answer (the request's filters changed, A9) drops
  it. The cursor of a relay is the lesser of its head's and its pages' cursors; each page
  contributes the last event of its own answer.

  The cache is not the source of the cursor: it also holds what the relay showed other
  subscriptions and earlier sessions, and a cursor taken from it can sit below events nobody asked
  the relay for (the cache holds the relay's week-old notes, the head backfills them, the relay
  returns today's 20: the cursor would be last week's and everything between would never be
  asked). A relay whose head request has not reached EOSE has not answered and is not paged yet.
  One cursor shared by all relays would skip events of a relay with a deeper history. The cursor
  is a second that can hold more events than the previous page took, so the next page starts at
  it, not one second below it.

  NIP-01 says "Newer events should appear first", a SHOULD. A relay that breaks it can only make
  the cursor too new, so a page repeats events or the same page again; it never skips one, and the
  end-of-history rule (A8) tolerates a repeating page. A request that asks several filters (routing
  can put two on one relay) gets no cursor and is not paged: the last frame says nothing about the
  other filters. A relay whose answer to a request had frames but none readable has no cursor
  either and reads as exhausted; an empty answer reads the same.

  Except an answer to a request that asked for no stored events (its filter's `limit` is 0;
  NIP-01: "When `limit` is zero, the relay MUST NOT return stored events"): it says nothing about
  older history. Its relay reads `Ready` with the cursor at now, and the first `load_older` pages
  it down from now (2026-11-02; the user found such a relay marked `Ended` on a real relay while
  its live events kept arriving).
- A5. The page is a clone of the builder (A16) under the source's scope with
  `Scope::with_exclusive_relays([relay])` layered over it (`SubscribeBuilder::scoped`, which
  layers as `Scoped::scoped` does, [fava](fava.md) A26, A27),
  so the source's signer and account stay. Its filter is the one filter actually sent to that
  relay (`RelayRequest::filters`, A4) with `until` set to the cursor (the lesser of that
  and the filter's own `until`) and `limit` set to `count` plus the number of events the source
  holds at the cursor second (read from the feed's own list, not the cache), which the page brings
  again and event ids merge; it can over-ask, never under-ask. A filter
  whose `since` is above the cursor gets no page. The head subscription's REQ is not touched.
- A6. A page keeps what its observation selects. Events the cache already holds reach it from
  its backfill, and the source's head observation does not see them: a held event arriving again
  from the relay changes nothing it selects. An event both select is one entry, held by both.
- A7. When a page's request hears `on_eose` or `on_closed`, the feed records the answer and calls
  `close()` on the page's subscription, not `stop()`: the relay REQ ends, the observation stays,
  and a deletion of a paged event still removes it. The page's cursor is the last readable event
  of its answer (A4). `on_closed` records nothing as asked, so the next `load_older` builds the
  same page again. A relay whose page has not answered gets no further page until it has (A14).
- A8. Pages add up and are never removed except by A9 and A20. The feed reports the end of
  history as `RelayStatus::Ended` (A17). A relay is not paged again once its latest page to this source
  reached EOSE and returned no readable event. The `until` includes the cursor second, so a relay at the
  end of its history returns the events at that second again; when the next page would repeat the
  previous one exactly (same `until` and `limit`), the feed asks once more with `until` one second
  below the cursor, because a relay that caps `limit` below the events it holds at that second
  also repeats. That page returning nothing readable is the end of that relay's history for this
  source; returning events moves the cursor on. The end is kept with the pages and reset by A9. A
  page's `until` and `limit` count as asked only when its answer reached EOSE: a page the relay
  refused (`CLOSED`, a rate limit, auth) is not the end and is not recorded, so the next call
  asks the same page again, from the oldest event the relay did return. If the previous page's
  events had not reached the feed's list yet, one `load_older` may skip the relay; the next asks
  it.
- A9. When a head's `requests()` change, the feed stops (`stop()`) the pages whose relay left the
  head's requests; the events only they selected leave the list, and the relay's paging state (A4,
  A8, A14) is forgotten with them. A relay still asked with other filters keeps its pages (A20).
  Other relays are untouched: the subscription sets `requests()` again on a route refresh whether
  or not anything changed, and outbox routing changes one relay's request without touching the
  others. The feed watches the requests, not the filters, because a page is built from the
  requests and they follow the filters later. A `load_older` that read the requests before the
  change cannot add its page afterwards, and a change a stopped page delivers late is ignored. A
  head's answer is tied to the filters of its request: a request with other filters starts a new
  answer, and the cursor waits for that answer's `on_eose`.
- A10. Dropping the last `Feed` clone and the last `events()` value stops every subscription the
  feed opened. The crate requires a Tokio runtime: it spawns a task per head watching its
  requests and one per source (it opens and ends heads
  as positions come and go, A3). Each page's observation has the waiting task of a live input
  ([fava-observations](observations.md) A17).
- A11. Sorting other than by time is the app's. It derives a list from `Feed::events()` with
  `fava-live`'s `zip` and `map` and its own rank input; `Feed` takes no sort closure and has no
  `sorted_by`. The README shows the pattern.
- A12. Open, not built: reposts shown as their target events and list virtualization. Each is the
  app's until the user asks. (Telling the app that a relay's history has ended is built: A17.)
- A13. The REPL has a `fava_feed` module (`Feed`) and a `Feed` card: a chip `≡ ↓N`, a card
  listing the events newest first with the relays each was seen on, a row per relay under the
  list, `↑N new` for arrivals the card holds back, and keys `l` (`$feed.load_older(20)`) and `n`
  (`$feed.reveal()`) ([End-to-end apps](e2e-apps.md) A92). Provenance and the held-back arrivals
  are the REPL's own and are not in the crate.
- A14. A `load_older(count)` that finds a relay not ready (A4: its head request has not reached
  EOSE, which also happens after a reconnect resets it; A7: its previous page is in flight) is not
  lost: the feed remembers `count` for that relay and sends the page when the block clears (the
  head's `on_eose`, or the page's answer). A
  later call for the same relay replaces the remembered count, as it supersedes the earlier call
  (counts do not add: an app that calls on every scroll event would multiply them). A call that
  sends at once clears the remembered one. A relay that leaves the head's requests loses it. A
  relay at the end of its history (A8) is not waited for. An in-flight page unblocks the relay
  only when it reached EOSE: a refused page (A8) does not trigger an immediate re-ask of the
  relay that refused it, and the app's next call does.
- A20. **A filter change keeps the loaded window (proposed 2026-11-02, awaiting the user; "it
  should remove what no longer applies and add what does apply").** Neither the head nor the pages
  of a changed filter end, and nothing is emptied.
  1. *The head follows the filter.* A head's subscription reads its position of the source's
     input live (`FilterInput::live` over `FilterInput::filters()`), so the change moves its
     observation and its REQs ([fava-observations](observations.md) A17: events that no longer
     match leave, held events that still match stay, the cache's new matches join, and every relay
     the head asks gets the new filter as a new REQ).
  2. *Pages drop what no longer applies.* A page's observation reads its relay's current request
     filters from the head's `requests()`, each bounded by the page's `until` and `limit`
     (`FilterInput::live`). When that request changes, the page refilters as the head does,
     without asking its relay again (its REQ closed at its EOSE, A7). A page still in flight is
     closed (`close()`) at once: its REQ asked the old filter. So an unfollowed author's events
     leave every page as soon as the head's request moves, which with outbox routing is the
     route refresh that follows the change.
  3. *Add what applies, per relay.* When a relay's request for a head changes, its target is the
     lesser of its current target, if it is still catching up, and the oldest second it had
     loaded (A4: the lesser of its head's and pages' cursors), so a second change during a
     catch-up never makes the window shallower. A relay the head did not ask before (outbox
     routing adds a new author's write relay) gets the head's target: the oldest second any relay
     of the head had loaded, so a new follow is filled across the span the user scrolled. The
     relay's position starts anew under the new filter (A9), and once the new request has its
     EOSE the feed pages that relay itself (A5), each page with `since` at the target, until a
     page reaches the target or returns nothing readable. The relay's cursor is then the target,
     not `Ended` (a `since`-bounded empty answer is not the end of history), and `load_older` goes
     on from there. Each such page asks for the count of the source's latest `load_older`, or the
     filter's `limit` if there was none, or sends no `limit`. A refused page is asked again by the
     next `load_older` (A8). A `load_older` that reaches a relay while it is catching up is
     remembered (A14).
  4. *Old pages go once replaced.* Pages built from an earlier filter count for nothing in
     paging (cursor, `pages`, end of history, in-flight state). They are stopped when their
     relay's catch-up ends, however it ends: the catch-up pages, which cover the same seconds
     under the new filter, then hold everything the old ones held that still matches.
  5. *Narrowing asks nothing.* A relay whose new request only narrows the old one (every filter
     is an old filter with each set field a subset and the other fields equal: an unfollow, a
     block, a kind removed) has every matching event of its span already: it keeps its pages,
     position and end of history, its pages refilter (2), and it gets no catch-up.
  6. A head whose filter still appears in the source's list keeps it; a list that changes shape
     pairs the remaining heads with the remaining filters by position, so removing one entry of a
     computed list does not move every other head. A head reads its filter with `get`, empty when
     the list has shrunk. A position that goes ends its head as A3 says.

  `Feed::relays()` shows a relay catching up as `Loading`. Cost of one change, besides
  fava-observations A17's: for each relay whose request moved, one cache read per page of that
  relay, and catch-up pages sent one after another, their number about the new filter's events
  between the target and the new head's oldest, divided by the count. A feed scrolled deep and
  given a wider filter asks each changed relay again for that depth, and a new author's relay for
  the head's whole span. A filter that mixes widening and narrowing (one author swapped for
  another) counts as wider.

  The 2026-06-19 "perspective changes should reset the window" holds as its parenthesis reads:
  what no longer applies leaves at once (1, 2). The literal reset the code does today (end the
  head, drop its pages, backfill afresh) is what the 2026-11-02 answer rejects.

## Design

`fava-feed` depends on `fava`, `fava-live` and `fava-primitives`.

```rust
pub struct Feed { /* cloneable handle */ }
impl Feed {
    pub fn new(subscriptions: impl IntoIterator<Item = SubscribeBuilder>) -> Feed;
    pub fn events(&self) -> Live<Vec<Arc<Event>>>;
    pub fn relays(&self) -> Live<Vec<RelayPaging>>;
    pub fn load_older(&self, count: usize);
}

pub struct RelayPaging {
    pub subscription: usize,
    pub relay: RelayUrl,
    pub head_answered: bool,
    pub pages: usize,
    pub cursor: Option<Timestamp>,
    pub status: RelayStatus,
}
pub enum RelayStatus { NotConnected, Loading, Ready, Ended, Unpaged, Closed(String) }
```

An app that lists the newest notes of an author from two relay sets, loads a page when the user
scrolls to the end, and ranks by closeness:

```rust
let notes = Filter::new().kind(Kind::TEXT_NOTE).author(author).limit(20);
let feed = Feed::new([on_a.subscribe(notes.clone()), on_b.subscribe(notes)]);

let events = feed.events();       // render this
let relays = feed.relays();       // a row per relay: loading, ended, closed...
feed.load_older(20);              // end of the list reached

let ranked = feed.events().zip(&closeness).map(|(events, closeness)| { /* sort */ });
```

Membership has one owner per fact: a source's head observation and each page observation say
what they select; the feed keeps, for each event, which of them select it, and the list is that
map in order.
