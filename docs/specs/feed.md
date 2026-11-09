# fava-feed

One live list of events merged from several sources, newest first, with older events loaded on
demand: the `fava-feed` crate. It sits above [fava](fava.md)'s `Fava::subscribe`.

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
handle the app changes later (fava A32); the feed follows it (A20).

> I dont understand the question; you mean empty it? no, it should remove what no longer applies and add what does apply I guess

2026-11-02, same session. An agent asked whether a filter change should reset the feed. This
changes A3 and A9, under which a changed filter ended its head and its pages. A20.

> let's not worry about how these changes affect pagination on fava-feed -- I don't care about that part so much

2026-11-02, same session, on a proposal that re-paged each changed relay to its old depth after a
filter change. A20 keeps only the head following the filter and pages dropping what no longer
matches.

> why do we need this FilterSnapshot thing at all? and FilterInput::live? why are tehre so many *Filter* symbols???

2026-11-03 12:18, Claude Code session `8979242c-16f9-46aa-adb1-f6c34aadbb7b`. An agent answered
that `FilterInput` and `FilterInput::live` should leave what `fava` exposes to apps and that the
feed should build its page lists through a lower-level door; the user answered "go" (12:21). The
whole exchange is in [fava-observations](observations.md#filter-types-apps-see). *Adjacent*: the
feed's heads and pages used that door. A21.

> "- None. Alice's feed asks relay A for older notes from Bob. She unfollows Bob, and routing no longer sends anything to relay A. Relay A's list becomes empty, and the page asks nothing." => wouldn't that mean then that fava-feed or fava-subscriptions (whichever owns this); would then just close the subscription to relay A?

2026-11-03 12:56, same session, quoting an agent's example of a page whose list of filters becomes
empty. The feed owns it and already does this: A9 stops a page whose relay left. A21.

> ah yeah, that's fine -- incidentally; is there a special limit at 2 filters in a subvscription in some way or what you're saying is that it can't grow? i.e. it can have 5, it just can't grow to 6?

2026-11-03 13:06, same session. An agent had said that `fava.subscribe([a, b])` cannot grow into
`[a, b, c]`, while a live field covers a set that grows. A source's number of filters is fixed;
A3, A21.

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

> isn't it way simple? say we ask 5 relays, one gives us 10 events where the oldest event is 1 year old, the other relays give 10 events each, relay 1's oldest event is 5 minutes old, the other relays are 10 hours old. the feed sots the 50 events we received chronologically; when the oldest event of one of the relays is reached (r1's) and the app decides we need older events it asks the relays that have the most recent last seen event (i.e. r1), and whatever events come in are sorted accordingly; it could be that r1 now sends us 10 events where the newest event is 12 hours old, so the newest events of this page would not be events from r1 but from some other of the relays that sent us stuff...

2026-11-06, relayed to the building agent by the coordinating session; session id and exact time
unavailable (the text is as relayed; "sots" and "1 year old" are as written). The list holds every
event received, sorted by time; `load_older` asks only the relays whose oldest event is the newest;
the page lands where its times put it. A23.

Adjacent, stated in [Product](product.md) and [Boundaries](boundaries.md): one way to do a thing
(a feed composes `Fava::subscribe` and opens no second read path), and no crate that only packs
boilerplate (the feed adds behavior: merging, order, paging).

### Reactive related-group content

> … a "feed of groups {bookmarked,admined,membered} of follows of current pubkey" …

> implement it all

2026-11-09, current Codex conversation; exact session identifier and UTC message times
unavailable. The full request is in [Protocols](protocols.md#reactive-related-group-list-and-feed).
It requires the feed's source selection to follow the live related-group query.

> to be clear, I dont mean that they are all bookmarked AND admined AND members -- I meant OR for all of those

2026-11-09 15:39 UTC, Codex session `01a1bf4c-f99c-7b10-b2fa-cb9a349b2dd8`.
Any requested relationship can contribute a source to the merged feed.

## Assumptions

- A25. **Reactive keyed sources (2026-11-09, implementation design).** `Feed::new` also consumes
  native lazy subscription descriptions from `fava`. `fava-feed` owns the dynamic registry,
  heads/pages and their event holders. Added keys open fixed builders; unchanged keys retain
  paging progress; removed keys release all their heads/pages and holders, leaving cache and
  publication facts alone. Previously obtained live event, paging, boundary and relay views
  reflect future registry changes. Event IDs deduplicate across every contributor. This extends
  A1/A3's formerly fixed source collection; each individual source's filters remain fixed as
  described there. The owning contract is in
  [Reactive simple-group composition](../notes/simple-group-composition.md). `close()` ends relay
  work for discovery, heads and pages while observations remain live; later children start
  closed. `stop()` ends discovery and all observations, retaining the last list. Neither pages
  after closure nor later source changes after stop reopen demand. All native feed views retain
  their owner until their final holder is released.

- A1. `Feed::new` takes unstarted `fava::SubscribeBuilder`s (the user, 2026-11-02: "couldn't it
  just take subscriptions? like Feed::new([ fava.subscribe(<filter>),
  fava.scoped(....).subscribe(<filter>) ])"). `Source` is deleted. Builders are separate because a
  scope carries the relay set and account, so filters that need different relays are different
  builders, and filters that share a scope are one builder (a builder holds several `Filter`s,
  each read by a head of its own, A3). This takes the 2026-08-24 idea of a feed of
  per-relay-set queries. The feed reads a builder's filters (`SubscribeBuilder::filters`)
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
  filter alone. A head is one of the source's `Filter` handles, started with that handle
  (`with_filters(&filter)`), so it follows the handle's changes itself and keeps its head (A20). A
  source's number of filters is fixed when it is made (A21). Dynamic source membership adds or
  removes whole sources and their heads (A25). Two handles with equal values are two heads, each with its own REQs; their
  events merge by id (A2). The feed has no other read path and keeps, besides who selects which
  event, only what A4 needs.
- A4. `load_older(count)` runs per head and, in it, per relay of the head's current
  `Subscription::requests()` that is at the boundary (A23). A request's cursor is the `created_at` of the last event the relay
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
- A5. The page is a clone of the builder (A16) with `.only_on_relays([relay])` chained on it
  ([fava-scope](scope.md) A28, built; it was `SubscribeBuilder::scoped` with an exclusive scope),
  so the source's session stays. Its filter is the one filter actually sent to that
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
- A8. Pages add up and are never removed except by A9. The feed reports the end of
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
  A8, A14) is forgotten with them. A relay still asked with other filters keeps its pages and its
  paging state (A20).
  Other relays are untouched: the subscription sets `requests()` again on a route refresh whether
  or not anything changed, and outbox routing changes one relay's request without touching the
  others. The feed watches the requests, not the filters, because a page is built from the
  requests and they follow the filters later. A `load_older` that read the requests before the
  change cannot add its page afterwards, and a change a stopped page delivers late is ignored. A
  head's answer is tied to the filters of its request: a request with other filters starts a new
  answer, and the cursor waits for that answer's `on_eose`.
- A10. Dropping the last `Feed` clone and the last `events()` value stops every subscription the
  feed opened. The crate requires a Tokio runtime: it spawns a task per head watching its
  requests. A page's observation is built from plain values and has no waiting task (A21).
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
- A20. **A filter change keeps the loaded window (2026-11-02, the user's "it should remove what no
  longer applies and add what does apply", and "no" when asked whether a follow should reset the
  pages; built).** Neither the head nor the pages
  of a changed filter end, and nothing is emptied. How a change affects paging is not designed
  further: the user said "let's not worry about how these changes affect pagination on
  fava-feed".
  1. *The head follows the filter.* A head's subscription reads the caller's `Filter` handle
     itself (A3), so a change moves its observation and its REQs
     ([fava-observations](observations.md) A17): events that no longer match leave, held events
     that still match stay, the cache's new matches join, and every relay the head asks gets the
     new filter as a new REQ, whose answer and later arrivals bring the relays' new matches.
  2. *Pages drop what no longer applies.* (An observation's `limit` bounds only its read of the
     cache; a held event that still matches stays, so a page whose window gains cached events of a
     followed author holds more than `limit`.) A page's observation reads the filters its relay
     was asked when the page started or, after a change, by its latest request, each bounded by
     the page's `until` and `limit`. When the
     head's request to that relay changes and the relay stays, the feed replaces the page's
     observation by one over the new request's filters with the same `until` and `limit`, without
     asking its relay again (A21). A page still waiting for its answer is closed (`close()`) at
     once, since its REQ asked the old filter, and replaced the same way. An unfollowed author's
     events leave every page when the head's request moves: `fava-subscriptions` re-routes on the
     filter change itself (lib.rs, `subscribe`'s task), so that is one task step after the head,
     not a later periodic refresh.
  3. *Nothing else changes.* Pages and each relay's paging state stay as they are (A9: the pages
     a request change keeps are matched by relay only; the filters-equal check stays only where a
     page is registered, A5), and the next `load_older` pages from the relay's existing cursor
     with its new request's filter. Older events that match only the new filter, below what the
     head's new request returns and above that cursor, are not fetched; a relay that had reached
     `Ended` under the old filter stays ended. Both are gaps, left as the user's words above leave
     paging.

  Cost of one change, besides fava-observations A17's: one cache read per page of each relay
  whose request moved, and for each such page one observation stopped and one started.

  The 2026-06-19 "perspective changes should reset the window" holds as its parenthesis reads:
  what no longer applies leaves at once (1, 2). The literal reset the code does today (end the
  head, drop its pages, backfill afresh) is what the 2026-11-02 answer rejects.
- A21. **Heads ride the caller's handles; pages are fixed lists, replaced when their request
  changes (decided 2026-11-03 on the user's "close the subscription to relay A?" and his "that's
  fine" to a fixed number of filters; built 2026-11-03).** The feed needs no list whose length changes,
  so `FilterInput::live` is deleted ([fava-observations](observations.md) A18) and every
  subscription the feed opens takes `Filter`s through `with_filters`. Its dependencies stay
  `fava`, `fava-live` and `fava-primitives`.
  - *Heads.* A head is `builder.clone().with_filters(&filter)` for each handle in
    `builder.filters()` (A3). The source-level refilter, the `Value` each head moved, the pairing
    of heads with filters by position and the task per source are deleted: the handle carries
    every change.
  - *Pages.* A page starts over its relay's request at that moment, bounded (A5), as a fixed list
    of `Filter`s the feed builds from those one-instant filters with `Filter`'s own setters (each
    set field of a `FilterSnapshot` has a setter of the same meaning: `ids`, `authors`, `kinds`,
    `custom_tags` per tag letter, `since`, `until`, `limit`). That conversion is private to the
    feed. The page records the request filters it reads now (`Page::base`, set again on each
    replacement); a route refresh sets `requests()` again whether or not anything changed, so
    `reconcile` compares against it. When the head's request to the page's relay differs from it
    and the relay stays, `reconcile` starts the replacement (same `until` and `limit`,
    `.use_relays(false)`, so no REQ; `only_on_relays([relay])` still admits only that relay's
    events; `observe` finishes its backfill before it returns) and then stops the old one, so an
    event both select never leaves the list. The swap happens in place on the same lane under the
    `Pages` lock, so the lane's cursor, pages and end are kept: a lane dropped and re-added would
    be the reset the user said no to. When the relay leaves, `reconcile` already stops the page
    (A9; `reconcile` and `Pages::retain` in lib.rs), which is the user's "just close the
    subscription to relay A". A page never reads an empty list.
  - *Decided: what a replaced page keeps (option 2; an agent decision made on 2026-11-03 under
    the user's "let's not worry about how these changes affect pagination on fava-feed -- I don't
    care about that part so much").* A refilter keeps every held event that still matches
    ([fava-observations](observations.md) A14); a new observation reads only its newest `limit`
    events in the window. So the replacement carries, for each new filter, a second filter
    restricted to the event ids the old page held (`ids` set, or intersected with the filter's own
    `ids`; same `until`; `limit` set to the number of ids, which reads all of them where the
    cache's default of 500 would not). The cache returns exactly the held events that still
    match, as a refilter does. Example: a page over relay A holds Bob's 20 notes, `limit` 20.
    Alice follows Carol, and the cache holds 20 newer Carol notes in that window. The page holds
    Carol's 20 and Bob's 20. The conversion and the copy are private to the feed. Not done, and
    why: accepting the loss would drop held events the cursor never reads again; keeping the page
    following its request needs a list whose length changes, which would keep `FilterInput` and
    `FilterInput::live` public. Costs that stay: the source's own `on_change` hears the
    replacement's initial set again, and a `skip_cache()` source's replacement reads nothing, so
    its page empties.
  - *Two filters on one relay are real.* `fava-routing` adds every router's picks per relay and
    removes none ("every pick is added and nothing already selected is removed", `refresh` in
    `crates/fava-routing/src/lib.rs`), so a relay can hold the whole filter and a narrowed one at
    once: the test `the_last_router_covers_only_what_nothing_earlier_covers_and_its_picks_stay`
    (`crates/fava-routing/src/tests.rs`) has the fallback relay holding `{alice, bob}` and then
    also `{bob}` after the outbox router picks Alice's relay. A relay in both `AppRouter` and an
    author's outbox gets the whole filter and the narrowed one the same way; the outbox router
    narrows only a filter with no `limit` (`narrow` in `crates/routers/outbox/src/lib.rs`), and
    `add_filters` in `fava-subscriptions` drops only equal filters. A page exists only for a
    one-filter request (A4, `cursor` in lib.rs); its replacement over two filters is a fixed list
    of two.
  - *Rejected.* Closing a changed relay's page and opening a fresh one with new paging state is
    the reset the user answered "no" to (A20); the replacement above keeps the window.
    Clearable `Filter` fields are new app surface that nothing needs once heads ride the handle.
    A head as a `Filter` the feed updates could not move to a filter of another shape, since a
    field can be replaced but not cleared, and the head needs no such update: the handle it rides
    is the caller's.
  - *Lost.* Equal filters in one source are no longer one head (A3). A feed whose source list
    grew needed `FilterInput::live`, which no app has now.
  - *Cost.* `crates/fava-feed/src/lib.rs`: `open`, `refilter`, `Head::input` and the source watch
    go; `open_head` takes a `Filter`; `page_relay` builds the page's `Filter`s; `reconcile`
    replaces pages; the page's `window` and `Done::gate` go (`Done` keeps its flag, which `attach`
    needs). `tests.rs`: the harness's `impl Into<FilterInput>` and the `FilterInput::live` uses
    become `Filter` handles, and `removing_one_entry_of_a_list_keeps_the_other_heads`, which tests
    a shrinking list, is deleted. `README.md` stops offering `FilterInput::live`. Elsewhere:
    `fava-observations`' `filter.rs` (the type, its `From` impls, the rustdoc example), `lib.rs`
    and tests, and its README; `fava`'s `lib.rs`; the REPL (A99 of
    [End-to-end apps](e2e-apps.md)); `docs/internals/outlines/reading.md`.
- A22. **Positional changes: `Feed::changes()`** (built; the user chose "Deltas now", 2026-11-06,
  [Swift bindings](swift-bindings.md) A5). The feed reports each transition of its ordered list
  as a `FeedChange`: positions removed (in the list before the step, highest first), positions
  inserted with their events (in the list after it, lowest first), and positions, in the list
  after it, whose event was replaced by its same-id upgrade. `FeedChange::apply` does them in that
  order. It is not a diff of two lists.
  - *Where the steps come from.* The list changes in two places only: `State::apply` (an
    observation's `ObservationChange`: removals first, then additions and upgrades) and
    `State::drop_key` (a page or head ends and releases everything it held). Both go through
    `State::release`, which only records that an event left. Each transition fills a `Step` (slots
    removed, inserted, upgraded) and `State::finish` turns it into one `FeedChange`. A page's
    `load_older` arrival, a page replaced after a filter change, a deletion, an expiry and a
    refilter are all observation changes or page drops, so every way the list moves is covered.
    A transition that changes nothing (an event another observation still holds, an upgrade with
    the same `Arc`) delivers nothing, which is also when `events()` does not wake.
  - *What the code made different from the plan.* An event removed and added again in the
    same transition appears in both `removed` and `inserted`; an event that joined and left inside
    one transition (not reachable from one `ObservationChange`, whose two lists share no id) is in
    neither; an upgrade of an event that joined in the same transition is folded into `inserted`.
    `updated` positions are in the list after the step, so they stay valid whatever the step
    inserted or removed.
  - *Cost.* Positions come from one walk of the ordered set up to the deepest slot the step
    touched, so a step costs O(deepest position + slots touched), not the list's length and not a
    comparison of lists. A feed with no `changes()` value alive computes none of it.
  - *Delivery.* `Feed::changes()` returns a `FeedChanges`. Its first change is the whole current
    list as insertions (nothing while the list is empty), taken under the same lock as the
    registration, so no step falls between it and the next. Each later transition is queued for
    every `FeedChanges` alive and wakes its `next().await`, which returns every change waiting as
    one vector in order: a burst of k changed rows is one wake and k rows of crossing. It is
    push: no polling, no timer. A `FeedChanges` nobody awaits keeps its queue, and keeps the feed
    open like `events()` (A10).
  - *`events()` stays.* The two do different jobs and neither can do the other's. `events()` is
    readable state: a `Live` that dependants read again, `zip` with an app's rank input and `map`
    into another order (A11), and that the REPL and any Rust app render; its signal carries no
    value ([Product](product.md) A3). `changes()` is incremental delivery for a holder of a copy
    that cannot afford to read the whole list again, which is a list in another language. Dropping
    `events()` would make every Rust consumer rebuild the list from steps, and dropping `changes()`
    makes Swift copy the whole list on each change. Nothing is migrated: the REPL's `fava-feed`
    module reads `events()` and keeps doing so.
- A23. **`load_older` asks the relays at the boundary; `boundary()` says where it is (built
  2026-11-06; the user's "isn't it way simple?" quote above).** The list stays what A2 says: every
  event received, sorted by time. A relay's *cursor* is A4's: the `created_at` of the oldest event
  it has sent. The *boundary* is the newest cursor among the relays that can page now:
  - counts first: a relay that is connected, has answered its head request, and is `Ready`;
    when none is, a relay whose last page was refused, then one with a page in flight (so the
    boundary is not `None` while pages are out, and an app's `load_older` then waits for the
    answer, A14);
  - does not count: not connected, not answered yet, `Ended`, `Unpaged`. A dead or silent relay,
    and a relay whose page never gets its EOSE, never hold the boundary still while another can
    page (measured: with in-flight pages counted, a page that took 20 to 40 s held the boundary
    and the repro idled that long). One boundary is read per `load_older` call, before any page
    goes out, so the relays paged by this call do not make the next relay the boundary. A refusing relay does not block the others;
    a call retries it when none is `Ready` (A8).

  `load_older(count)` pages only the relays whose cursor is the boundary (ties all), replacing
  A4's "per relay of the head's current requests". A relay not at the boundary is not asked; one
  that had not answered yet is asked when it answers only if it is then at the boundary (A14). After
  the page that relay's cursor is older and the boundary is the next relay's. The page's events
  sort into the list by time, so they can land above rows already there (a relay's 11-hour-old note
  above another relay's 12-hour-old page).
  - *Why the last row is not the trigger.* A relay that holds few of the notes answers a page
    reaching years back, and its oldest event stays the last row while the busy relays page above
    it (measured in
    [Swift showcase scroll, simulator](../measurements/swift-showcase-scroll-simulator.md)).
    `Feed::boundary()` is a `Live<Option<Timestamp>>`: the boundary, `None` when no relay can
    page. A view pages by `Feed::row_appeared` (A24), which compares a row with it; each page
    moves the boundary to the next relay, so the trigger fires again as the user scrolls while any
    relay can page.
  - *A page that gets no deeper.* A page includes its cursor second, so one that returns nothing
    older leaves the boundary where it was. The feed asks that relay again at once with the same
    count (A8's repeat rule turns the repeat into the probe one second below, and that into the
    end), so a `load_older` does not leave the boundary on a relay that has nothing older.
  - *Dropped:* a rule that showed only events newer than the newest cursor. It kept the list
    contiguous by withholding loaded events and moving rows in and out; the user's model shows
    everything received.
- A24. **`Feed::row_appeared(created_at, page_size)` is the one call a view makes to page (built
  2026-11-06; the user ruled that `fava-feed` owns pagination, relayed by the coordinating
  session, his words not at hand).** Before it, every app copied the decision into its view code
  (`if rows.reachesBoundary(row) { rows.feed.loadOlder(count: 100) }` in each row's `onAppear`).
  The call is made for every row that appears, and Rust decides:
  - a row at or older than the boundary: `load_older(page_size)` (A23);
  - a row newer than it: nothing;
  - *no boundary yet* (no relay can page): the row is remembered, as the oldest such row and the
    latest `page_size`, and the first boundary that appears after it is compared with that row
    (the feed watches its own boundary, no view involved). This closes the hole of a list shorter
    than the screen: all its rows appear before the relays answer, no row appears again, and with
    a view-side trigger no page was ever asked. It is consumed once; a row that appeared while a
    boundary existed is not remembered, so a user at the very end of the list pages one relay
    per appearance as before, not every relay in a row.
  - The page size is the caller's argument. The feed has no default, and the Swift `rows.appeared(_:pageSize:)`
    has none either. `load_older(count)` stays for a "load more" button.
  - `Feed::boundary()` stays public for an app that shows it, as the REPL does (`$feed.boundary`).
    Swift does not project it: the one door for paging from Swift is `rowAppeared`.

## Design

The reactive-source extension in A25 preserves each native source's filtering and pagination
rules. Generic lazy query descriptions remain in `fava`; `fava-feed` owns all running content
heads/pages and their live registry. No protocol crate supervises a second source runtime.

`fava-feed` depends on `fava`, `fava-live` and `fava-primitives`.

```rust
pub struct Feed { /* cloneable handle */ }
impl Feed {
    pub fn new(subscriptions: impl IntoIterator<Item = SubscribeBuilder>) -> Feed;
    pub fn events(&self) -> Live<Vec<Arc<Event>>>;
    pub fn changes(&self) -> FeedChanges;
    pub fn relays(&self) -> Live<Vec<RelayPaging>>;
    pub fn boundary(&self) -> Live<Option<Timestamp>>;
    pub fn load_older(&self, count: usize);
    pub fn row_appeared(&self, created_at: Timestamp, page_size: usize);
}

pub struct FeedChange {
    pub removed: Vec<usize>,                    // before the step, highest first
    pub inserted: Vec<(usize, Arc<Event>)>,     // after the step, lowest first
    pub updated: Vec<(usize, Arc<Event>)>,      // after the step
}
impl FeedChange { pub fn apply(&self, list: &mut Vec<Arc<Event>>); }
impl FeedChanges { pub async fn next(&mut self) -> Vec<FeedChange>; }   // never empty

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
let notes = Filter::new().kinds(KIND_TEXT_NOTE).authors(author).limit(20);
let feed = Feed::new([on_a.subscribe(&notes), on_b.subscribe(&notes)]);

let events = feed.events();       // render this
let relays = feed.relays();       // a row per relay: loading, ended, closed...
feed.load_older(20);              // end of the list reached

let ranked = feed.events().zip(&closeness).map(|(events, closeness)| { /* sort */ });
```

Membership has one owner per fact: a source's head observation and each page observation say
what they select; the feed keeps, for each event, which of them select it, and the list is that
map in order.
