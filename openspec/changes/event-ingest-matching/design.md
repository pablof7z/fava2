> Reconciled with `separate-relay-event-ownership`: batch acceptance now carries one
> source separately, `Events` is non-generic, held copies are verified before source
> attribution, and relays call `Events` directly. Earlier type names below document
> the already-landed implementation sequence rather than an API to preserve.

## Context

See proposal.md for why. This change starts from master once `save-before-delivery` and `relay-subscription-sharing` are archived. Line numbers are at `ef6e1f5`. Code those changes rewrite is named by function.

### Relationship to save-before-delivery

**Inherited, not restated.** The number is `save-before-delivery`'s design decision.
- The store's two additions: `has_event_id(id) -> Result<bool>`, exact, and `save(&[Delivery]) -> Result<Vec<bool>>`, whether each delivery's event is held afterwards; the rules stay in the stores (1).
- `fava-events` with no snapshot, no rules and no lock. Accepting: an ephemeral event seen recently delivers nothing, and otherwise is verified, remembered and delivered; a held event is a copy, saved, with nothing delivered; a new event is verified, saved, and delivered if the save says it is held. `accept` returns `Result<(), AcceptError>`, where `AcceptError` is `BadId`, `BadSignature`, `Closed` or `Store` (2).
- A watch registers, then queries the store, and anything seen twice collapses by id (3).
- Callers map `AcceptError`; Publications, RelayHints and the explorer read `sources()` (4). `relay-subscription-sharing` deletes `seen_on`.

**Pending: how watches follow replacement, deletion and expiry.** Two options are open with the user: (a) watches apply the rules themselves, as `save-before-delivery` decision 2 says today; (b) `save` also returns the ids it removed, and watches drop those. This change specifies neither until the decision arrives. Decision 3's "Removals" part lists what waits on it.

**Added by this change:** batch accept (decision 1); the indexed matcher (2); the watch's current map and net queue, for added events (3); refilter queries (4); the batch acceptor (5); subscription requests, replies, readers, queues, incremental sync and sharing (6); the facade (7); the multiplexing benchmarks and thresholds (9).

**Dropped from this change's earlier plans:**
- the store-free `Events`, the cache sink and `CacheWriter`;
- pending batches, `Opening`, numbered openings and `Drained::opened` (decision 6 says what replaces each problem they solved);
- `EventStore::immediate()`;
- the rule memory, `held_by_coordinate`, `deadlines`, per-watch admission and `is_rule_event`;
- rule queries, a check-and-save lock, locked accept steps and waking under a lock;
- save reports, outcomes per delivery, removed ids, commit numbers, the reorder buffer and delivery in commit order, `Delivery::verified`, a store-driven expiry timer (`next_expiry`, `remove_expired`), the not-held copy path and its order exception, `SAVE_CHUNK` and the buffer's budget: `save-before-delivery` has none of them;
- recent verifications (`recent_verified`, `RECENT_VERIFIED`) and waiting on another accept's verification: `has_event_id` gates verification, and a copy that arrives before the first save returns, or a copy of a refused event, is verified again;
- store-call counts, and any reading or comparing of sources in `fava-events`;
- `OrderKey` as the order of `fava-subscriptions`: `Match::wins_over` stays its one comparison;
- `Fava::cache()`, `Fava::cache_error()`, and removing `Results::error` and `SubscribeError::Store`. Accepting returns store errors to its caller, and `Events::watch` and `Watch::refilter` still fail when their query fails, so `Results::error` (`crates/fava-subscriptions/src/lib.rs:290`, set at `:531-534`) and `SubscribeError::Store` (`:297`, set at `:380`) keep their setters and their meaning;
- the explorer reading sources from watches: a query after a relay read sees every source;
- all `fava-relay` REQ design: merged wires, kept events and replay, replies-only REQs, per-wire delivery and its filter checks, and the `relay-access` spec delta. They belong to `relay-subscription-sharing`.

### Relationship to relay-subscription-sharing

That change lands after `save-before-delivery` and before this one, and owns all `fava-relay` REQ handling: combining REQs in a few-millisecond debounce before sending; after sending, sending only the set difference against compatible open subscriptions and holding references to them; never merging, narrowing or replacing a sent REQ; deleting `Shared::merge`; replies from a dropped connection; replies-only REQs; delivering to a sent subscription's readers without scanning every reader; and replay for joiners. This change touches `fava-relay` only at the acceptor (decision 5), and names none of that change's API.
- **Dependency:** `fava-subscriptions` and Outbox's lookups open replies-only REQs through that change's API, and receive only EOSE and CLOSED from them.
- **Dependency:** handing an event to a subscription held only by replies-only REQs costs no per-reader work; the frame-path numbers of decision 9 assume it.

### What else constrains it

- **Watches.** Today delivery checks each added record against every watch's filters (`crates/fava-events/src/lib.rs:868-895`, `:1037-1050`). A watch keeps `reported` ids and an unbounded `queue` (`:813-817`). `Watch::current()` returns the opening's matches as `&[EventRecord]` (`:910-912`).
- **The relay acceptor, today.** `run_pipeline` awaits one acceptance per event before handing it on (`crates/fava-relay/src/relay.rs:875-898`). `RelayContext` holds an injected async per-event `EventAcceptor` (`src/context.rs:29-31`) or `Events` behind the private `Cache`, whose `accept` also takes one event (`:34-61`).
- **Subscriptions.**
  - `subscribe` opens the watch before building the `Core` and before the network task (`crates/fava-subscriptions/src/lib.rs:367-435`).
  - `sync` refilters under the `Core` lock (`:526-536`), then rebuilds the overlay (`:647-694`) and diffs it, and `results()` clones the map (`:573-581`).
  - `run_network` reads `Request::current()` itself (`:868`), opens a `Req` per REQ (`:914`) whose task forwards every item (`:919-920`), ignores events (`:985`), and recomputes replies only for relays it touched (`:951-966`).
  - A reader's queue starts with the current matches only (`:583-592`), and `next()` takes the whole queue and puts the rest back (`:722-731`).
  - Groups show the winner by `Match::wins_over`, newest `created_at` then lowest id (`:255-258`, used at `:662`, `:676`, `:684`).
- **Wakes.** A `Changes` wake means "this may have changed, read again" (`crates/fava-live/src/lib.rs:391-392`). `Notification::notify` `send_replace`s on a watch channel (`:158`), so a stalled observer never accumulates wakes.
- **Routers.** Outbox watches with `fava.events().watch(..)` in `new` (`crates/fava-router-outbox/src/lib.rs:40-43`) and holds lookup `Req`s (`:96`, `:114`). RelayHints clones `fava.events()` (`crates/fava-router-hints/src/lib.rs:24`), opens a watch per route on the ids it references (`:68-70`), and reads the sources of its opening matches and `Added` records (`:72-77`, `:95-98`).
- **Facade.** `Fava::events()` (`crates/fava/src/lib.rs:175`) and `Fava::accept(event, source)` (`:187-193`). `Fava` has no `watch`, `query` or `count` (`git grep -n -E "pub fn (watch|query|count)\(" -- crates/fava/src` → exit 1).
- **Absent today:** `Live::ptr_eq` (`git grep -n "fn ptr_eq" -- crates/fava-live` → exit 1) and `imbl` (`git grep -n imbl -- Cargo.toml crates/*/Cargo.toml` → exit 1).
- **nostr 0.45.3.** `Filter::match_event` with `MatchEventOptions` (`filter/mod.rs:32-48`, `:674`); an empty `ids`, `authors` or `kinds` set matches every value (`:606-609`, `:612-616`, `:652-656`) and an empty tag set matches nothing (`:642-648`).
- **`imbl` 7.0.2** is the latest on crates.io (Rust 1.85; the workspace is on 1.90). `OrdMap` clones in O(1) and updates in O(log n) by copying one path.
- **Measured saves.** `event-cache-stores`' benchmark (`.claude/worktrees/agent-acfe8b4797a5f47bd/openspec/changes/event-cache-stores/benchmarks.md`, "Fill and save"), at 10,000 to 1,000,000 stored events, p50: one save of one event, memory 0.96–2.5 µs and redb 145–225 µs; one save of 500 events, memory 0.67–1.11 ms, redb 9.9–47 ms, SQLite 27.5–75 ms.
- **Before numbers** of the multiplexing benchmark were recorded on `ef6e1f5` in `.claude/worktrees/ingest-matching/openspec/changes/event-ingest-matching/benchmarks.md`, at reduced iteration counts that it states.

## Goals / Non-Goals

**Goals:**
- multiplexing first: a copy of a held event is not verified, and an event arriving from several relays is delivered once to each holder; delivery work grows with the event's holders and waits on no observer; a subscription reader that stops reading keeps at most one item per event;
- several events per save, without holding an early event behind a long burst;
- matching work per event bounded by the watches that name its values; subscription updates bounded by what changed;
- one door for app code to accept events, with sources only from relays.

**Non-Goals:**
- anything `save-before-delivery` owns: the store contract, the rules, the accept path;
- how watches follow replacement, deletion and expiry, until it is decided;
- `fava-relay` REQ handling (`relay-subscription-sharing`);
- scopes (`scoped-operations`).

## Decisions

### 1. Batch accept

```rust
impl<S: fava_event_store::EventStore, C: Clock> Events<S, C> {
    /// Accepts deliveries in order, one result per delivery.
    pub fn accept(&self, deliveries: &[Delivery]) -> Vec<Result<(), AcceptError<S::Error>>>;
}
```

It replaces `save-before-delivery`'s `accept(event, source)`, so there is one door, taking `Delivery` as the store's `save` does. `AcceptError` stays `save-before-delivery`'s. Whether a delivery was a copy is seen in the store and the watches, never in the result.

```text
accept(deliveries):
  closed → every result Err(Closed)
  ephemeral d: save-before-delivery's steps (seen recently → Ok, delivering nothing;
               verify; remember id; deliver → Ok)
  other d:     copy = store.has_event_id(d.event.id)
               not a copy: verify id, then signature → Err(BadId | BadSignature)
  held = store.save(the valid non-ephemeral deliveries, in order)
  copy → Ok, delivering nothing
  new, held → deliver, in order → Ok
  new, not held → Ok, delivering nothing
```

- **One save per batch.** The store applies its rules to the batch in order, inside its own `save`, so a note and its deletion in one batch are decided in that order. A failing save returns `Store` for every delivery in it, and nothing is delivered.
- **Where verification happens.** On the caller's thread, which for relays is `run_pipeline`'s blocking task (decision 5), outside every lock and before the save. Only events the store does not hold are verified. Batches from different relays verify in parallel on their own pipelines.
- **Batch size.** Relays pass at most `MAX_BATCH = 64` events per call (decision 5). A batch's first event is delivered only after the batch's verifications and save, so the cap bounds that wait: at most 64 × `a₅₀`, which is 4.8 ms at the 75 µs limit task 1.5 checks (decision 9), half the 10 ms item budget. The earlier cap of 1,000 would hold the first event behind up to 1,000 verifications, tens of milliseconds.
- **Concurrent batches** are not ordered against each other. Delivery follows each save's return, and `save-before-delivery` accepts that order between concurrent accepts can differ from the store's (its Risks).

**Copies the store does not hold yet.** `has_event_id` is the only gate. Copies of a new event that arrive on several pipelines before its first save returns are each verified, in parallel on their own pipelines, and each save records its source; watches collapse them by id (decision 3), so each holder gets the event once. A copy of an event the store refused is verified again. Neither costs more than one verification per copy, and `fava-events` keeps no memory of verifications and no accept waits on another.

### 2. The indexed matcher

`crates/fava-events/src/matcher.rs` replaces checking every watch on delivery:

```rust
struct Matcher {
    entries: Vec<Option<Entry>>, free: Vec<usize>,
    by_filter: HashMap<Filter, usize>,               // the filter without `limit`, `since`, `until`
    ids: HashMap<[u8; 32], Vec<usize>>,
    hex_tags: HashMap<(SingleLetterTag, [u8; 32]), Vec<usize>>,   // `e` and `p` values
    tags: HashMap<(SingleLetterTag, Box<str>), Vec<usize>>,       // other values, looked up by &str
    authors: HashMap<[u8; 32], Vec<usize>>,
    kinds: HashMap<Kind, Vec<usize>>,
    always: Vec<usize>,
    probe: u64,
}
struct Entry { filter: Filter, watches: Vec<(WatchId, Option<Timestamp>, Option<Timestamp>)>, checked: u64 }
```

- **Sharing.** Filters equal but for `limit`, `since` and `until` share one entry. Each watch keeps its own `since` and `until`, compared after the shared check, so live feeds opened with `since` = now share one entry.
- **Filing.** A new entry is filed under the first anchor that applies:
  1. `ids`: each id;
  2. a tag `e`, `p`, `a` or `q`: each value of the one with the fewest values;
  3. `authors`: each author;
  4. another tag letter: each value of the one with the fewest values;
  5. `kinds`: each kind;
  6. otherwise `always`.

  A filter with an empty tag set, which matches nothing, is filed nowhere. A filter with an empty `ids`, `authors` or `kinds` set is filed as if that field were absent, because nostr matches an empty set as every value.
- **Why this order.** A thread (`#e`), notifications (`#p`) or reactions are far narrower than everything an author publishes; other letters are broader than one author; nearly every filter names a kind.
- **Probing.** An event builds its tag set once: letter to values, with `e` and `p` hex values decoded to `[u8; 32]`. It then probes its id, each tag value, its author, its kind and `always`, without allocating. Each entry found is stamped and checked once, with `match_event(event, MatchEventOptions { tags: false, since: false, until: false, ..MatchEventOptions::new() })` plus a check of the filter's tags against the prebuilt set.
- **The registry.** The matcher is where watches register (`save-before-delivery` decision 3). Deliveries from concurrent accepts read it; registering, refiltering and dropping a watch write it. A watch still opening or refiltering is filed under both its old and new filters, so an event matching either reaches it.
- **Cost.** O(1 + t) hash lookups, whatever the number of watches, plus one check per entry found.

*Rejected: counting indexes (k-index, SIFT).* Every event touches every filter naming its kind, which is O(W) again.

### 3. Watches keep their current map and a net queue

```rust
impl Watch {
    /// What the watch holds now, including changes not yet drained. O(1).
    pub fn current(&self) -> OrdMap<EventId, EventRecord>;
    /// The changes since the last drain, and the map they bring the caller to,
    /// from one acquisition of this watch's lock.
    pub fn drain(&self) -> Drained;
}
pub struct Drained {
    pub changes: Vec<Change>,
    pub current: OrdMap<EventId, EventRecord>,
}
```

- **Current.** A watch holds `current: imbl::OrdMap<EventId, EventRecord>` in place of `reported` ids; its keys are the reported ids. Ephemeral events stay out of it. `Watch::current()` changes from the opening's matches to this map, so it names one thing: what the watch holds.
- **Delivering an event.** The matcher finds the watches whose filters match and whose own `since` and `until` it meets. Each inserts the record into `current` unless it already holds the id (O(log R), copying one path when a clone shares the map), queues the change and is woken. A repeat of a held id changes nothing, which collapses copies delivered by concurrent accepts.
- **Delivering to many holders** costs O(k log R) and k wakes for k holders; the 1 µs per-holder budget of decision 9 includes the wake. When results clones are held elsewhere, each insert also allocates the O(log R) nodes of its copied path.
- **A copy** is delivered to no watch. A held record keeps the sources it had when it was reported; `fava-events` never reads or compares sources, and a reader that needs every source queries the store.
- **The queue is net per event.** It holds the difference between what the watch held at its last drain and what it holds now:
  - `Added(record)` for an event it holds now and did not hold then;
  - `Removed(id)` for an event it held then and does not hold now;
  - `Added(record)` once for each ephemeral event, never followed by `Removed`.

  An event added and removed between two drains is queued neither way, so a watch nobody drains keeps at most one change per event it held then or holds now. `drain` returns `Added` in id order, then `Removed`.
- **Locks.** Each watch's `current` and queue sit behind that watch's own lock, taken by delivery and by `current` and `drain`. `drain` swaps the queue out and clones the map in O(1) under the watch lock, and sorts after releasing it, so delivery to that watch waits at most for that swap. Nothing in `fava-events` waits for a watch to be drained.
- **Why `drain` returns the map.** A subscription recomputes coordinate groups from what the watch holds. Reading `current()` and draining separately would let an `Added(E)` delivered between the two reach the map but not the changes, so E's group would never be recomputed. Keeping a private copy of every held record instead is the `stored` copy decision 6 drops.
- **Dropping a watch** unregisters it from the matcher: O(filters + held events).

**Removals: pending.** How a watch learns that an event it holds was replaced, deleted or expired waits for the user's choice between (a) watches applying the rules themselves and (b) `save` returning the ids it removed (Context). Until then this change does not specify:
- how removals reach watches, or whether a `holders` index from event id to holding watches exists;
- how expiry reaches watches;
- the requirement that reporting a removal examines only the watches holding the event;
- the "a watch nobody drains" and "a note and its deletion before the next drain" scenarios and counts;
- the watches-against-the-store differential test;
- the cost of removals in decision 9's thresholds;
- keeping a watch's removals working on `current` once it replaces `reported` (task 2.2);
- the "a stalled reader" count of decision 9 and its test in task 4.2;
- the `event-subscriptions` scenarios "One stalled subscription", "A reader falls behind" and "A seeded match removed before it is read";
- the rule events in timed runs: until the decision, the timed runs over `signed-1m.jsonl` and `real.jsonl` feed only events no rule removes (no replaceable or addressable kind, no kind 5, no `expiration` tag).

The net queue above already handles `Removed` once a removal path exists.

### 4. Refilter queries only what changed

A refilter today queries the whole new filters and removes reported ids missing from the result. With a `limit`, growing a list of authors could then remove held matches. This change keeps registering before the query and keeps the old filters on failure, and changes what it queries and removes:
- **Queries.**
  - For a filter whose only change is values added to one set field (`ids`, `authors`, `kinds`, or a tag): that filter restricted to the added values, keeping its `limit`.
  - For a filter with any other change, or a new filter: the whole filter.
- **Removals.** `Removed` for held events that no filter of the new set matches (`match_event`, ignoring `limit`), never for events merely missing from a limited result.
- **No query.** A refilter that only removes values or filters makes no store query: it swaps the filters, files them in the matcher and queues the removals. `watch(vec![])` makes no store query either.
- **Failure:** the old filters come back, what arrived meanwhile is applied through them, and `refilter` returns `Err`, so `Core::sync` retries on its next wake.

### 5. The batch acceptor

```rust
pub trait EventAcceptor: Send + Sync + 'static {
    fn accept(&self, deliveries: &[Delivery]) -> Vec<EventAcceptance>;
}
```

- It replaces `fava-relay`'s async per-event `EventAcceptor` and the private `Cache::accept`, so batch accept (decision 1) is reachable from relays through one door.
- `Events<S, C>` implements it in `context.rs` by mapping each `AcceptError` to `EventAcceptance` as `save-before-delivery` decision 4 leaves it. `RelayContext` holds it as `Arc<dyn EventAcceptor>`.
- `fetch-events` and the test acceptors implement it by verifying and appending.
- **The one call site.** `run_pipeline` takes the event it received plus the events queued behind it, up to `MAX_BATCH = 64`, stopping before any reply, and calls `accept` once in a blocking task. What it does with each accepted event, and with replies, is `relay-subscription-sharing`'s. A batch never spans a reply, so `EOSE` still follows its events.

### 6. Subscriptions

`Core` keeps:
- `revisions` of the request's live sets;
- the last unsigned-publications snapshot;
- `unsigned: HashMap<EventId, Match>`, the matching unsigned publications (today's `pending`, renamed);
- `groups: HashMap<Coordinate, BTreeSet<EventId>>`, the held and unsigned members of each coordinate;
- `shown: imbl::OrdMap<EventId, Match>`.

`stored`, today's copy of the watch's events, is dropped: `drain` returns the watch's map (decision 3).

`sync`:
1. **Request.** Skip `Request::current()` when the revisions are unchanged. Otherwise materialize the request. If it changed, in one hold of the `Core` lock: `watch.refilter(new)`, then on success number the applied request, reset every relay's reply to no EOSE and no CLOSED, and drain. On failure keep the old request and set `Results::error`, as today.
2. **Current.** Drain: the changes, and the `current` map they bring `Core` to. Group recompute reads only that map.
3. **Unsigned.** Diff the unsigned publications only when their snapshot's `Arc` changed.
4. **Recompute** only touched ids and coordinate groups. A group shows its first candidate by `Match::wins_over`, newest `created_at` then lowest id, among held members and unsigned members whose id is not held. `wins_over` stays the one comparison in `fava-subscriptions`, because unsigned members are not nostr `Event`s; a test shows it agrees with `impl Ord for Event` for signed versions.
5. **Emit** `Item::Event` or `Item::Removed` for differences, events first.

`results()` clones `shown` in O(1). Today's `overlay` stays as `#[cfg(test)] fn overlay_reference`, the oracle of the incremental-sync differential test.

**A request change is applied in one `Core` lock hold.** `refilter` is synchronous: it returns once the new matches are in the watch's `current`. Holding the `Core` lock across it makes "apply the request, hold its cached matches, reset its replies" one step. Numbered openings bought that with an opening number per watch, a stored awaited number and a level no drain consumed. Each problem they solved:
- **A relay's EOSE never shows before the cached matches.** `subscribe` opens the watch, holding its cached matches, before the `Core` exists and before any REQ is made. A changed request's matches enter `shown` in the same lock hold that resets its replies, and a REQ it opens is made only by the network pass after that hold.
- **Several readers of a shared `Core`.** No reader can observe the applied request without its matches, or its matches beside the previous request's replies: both change in one hold, and readers are seeded and pop under that lock.
- **The stale-number race.** No opening outlives the lock hold that applied its request, so there is no opening number to store or compare. The request number stays, because relay replies still arrive from REQs opened for earlier requests ("Relay replies").

Cost: while a request change's store query runs, that `Core`'s readers, `results()` and `reply` wait for it. `fava-events` never takes a `Core` lock, so accepting and other `Core`s do not wait. Today `sync` already holds the lock there (`:526-536`).

**Relay replies.** `Results::relays` describes the REQs of the request `Results::events` reflects. A subscription sees only the replies of its own replies-only REQs (dependency on `relay-subscription-sharing`), so none of this depends on how that change sends or shares them.
- **The applied request's number.** `Core` numbers each request `sync` applies; this is not the `revisions` of the live sets.
- **One request.** Each network pass runs `sync`, then takes the applied request's filters and number from `Core` under one lock, instead of reading `Request::current()` itself (`:868`). It opens each REQ it needs as a replies-only REQ (today a `Req`, `:914`), so its forwarding task carries only EOSE and CLOSED. It then recomputes the reply of every relay it asks from the REQs it keeps, as `:951-966` does today for touched relays only. A REQ kept unchanged keeps the EOSE or CLOSED it recorded.
- **REQ tokens.** Each `OpenReq` gets a token from a counter private to `run_network`. The forwarding task sends it with each reply, and a reply whose token differs from `open[key]`'s is dropped. A late reply from an aborted REQ (`:942`) therefore never counts for a new REQ with the same `(relay, filter_key)`, as when authors go Bob → Carol → Bob. `fava-relay` exposes no per-REQ number today (`git grep -n -E "pub fn (id|subscription_id|number|token)\(" -- crates/fava-relay/src` → exit 1), and the token needs none.
- **Checked where it is stored.** `Core::reply(relay, reply, item, number) -> bool` runs its own `sync`, then compares `number` with the applied request's number under the lock that stores the reply. When they differ it stores nothing and returns `false`.
- **Why both.** The token says which REQ a reply came from; the number says which request the results show. A kept REQ spans numbers, and a reopened key needs a new token, so neither stands in for the other.
- **A refused reply is kept, not lost.** A REQ records its EOSE or CLOSED only when `reply` accepts it. When `reply` refuses, the loop keeps refused replies in arrival order, runs the next pass at once, then handles each again if its token still matches `open[key]`, dropping it otherwise. Replies refused a second time stay kept, in order, until the pass after the next wake, so the loop never spins.
  - *Rejected: dropping the refused reply.* A kept REQ would lose its EOSE for good: it never records it, and the relay does not send it again.
  - *Rejected: checking the number before each reply.* It still races `sync` outside `reply`'s lock.
- **Items follow the level.** `Item::Eose(R)` is queued each time R's level turns from no EOSE to EOSE, from an accepted reply or a pass's recompute (today that recompute queues nothing, `:958-965`). `Item::Closed` is queued for each accepted CLOSED. This keeps two answers today's code gives: route growth that adds a REQ on an answered relay turns its level off and on and yields EOSE again (`:951-966`, `:986-998`); a second CLOSED with another message yields its own item (`:1001-1008`).

**Readers.** A reader is created on the first `next()` (`:709-717`). Its queue starts with:
- the current matches;
- then `Item::Eose(relay)` for each relay whose EOSE `Results::relays` shows, and `Item::Closed` for each CLOSED it shows, in the level's relay order.

Live items follow. Seeding runs under the `Core` lock that `reply` and the recompute queue items under, so each reader gets each shown reply exactly once: seeded if it showed before the reader existed, queued otherwise. After a request change the level resets, and the reader gets `Item::Eose(R)` again when it turns back on. An `Item::Eose` queued under an earlier request stays in the queue as ordered history.

**A reader keeps at most one unread item per event.** Each reader indexes its unread event items by id, and `next()` pops one item under the `Core` lock. A reader's view is what it has popped; seeded items count as unread. When an item for event X is queued while an unread item for X is in the queue:
- `Item::Event` replaces the unread `Item::Event` or `Item::Removed` in place;
- `Item::Removed(X)` replaces the unread `Item::Event` in place when X is in the reader's view, and otherwise drops it and queues nothing.

Whether X is in the view is fixed when the first unread item for X is queued, and a replacement carries that fact over. So an event seeded and removed before it is read yields nothing. Items for different events are never merged, so "Signing fails" still yields the unsigned event's removal and the version it had hidden. `Item::Eose` and `Item::Closed` are never dropped and keep their order, and a replaced item keeps its place, so a relay's EOSE still follows the events before it. A stalled reader therefore keeps at most one item per event in its view or shown now, plus one reply item each time a relay's level turns on and one per CLOSED. Nothing waits on a reader.

**Queue storage.** A reader's queue is a slab of entries, each an `Item` with previous and next links, threaded into one list in queue order. The reader keeps the head, the tail and the slab's free list, and the unread index maps an event id to its entry's slab key.
- **Push** takes a free entry or grows the slab and links it at the tail; **pop** unlinks the head and frees it; **replace** overwrites the indexed entry in place; **drop** unlinks and frees it. All are O(1), and freed entries are reused, so there are no holes and no compaction.
- **Shrink.** On the reader's own pop, when the slab's capacity exceeds 4 × its live entries, the reader rebuilds it at 2 × them, relinking in order and rewriting its index: O(live entries). Only a reader's own `next()` does this, never a `sync` or `reply`.
- **Bound.** Capacity is at most 2 × the peak unread entries since the last rebuild, and after a pop at most 4 × the unread entries.
- **Changes cursor.** `Core` builds its derived wake view once, and each reader takes one `Changes` cursor from it when created and keeps it across `next()` calls. Today `next()` builds a new derived `Live` on every call (`:607-609`, `:719`).
- **`flat_map`'s reader** takes all its items at once (`:770`): it empties the queue and clears the index together, and applies the same rebuild rule itself, since take-all never pops.
- *Rejected: a `VecDeque` of numbered slots with compaction.* A stalled reader's queue usually starts with a seeded item or a reply item, which are never dropped, so front compaction never reaches the holes behind it.
- *Rejected: `BTreeMap<u64, Item>`.* Every push and pop is O(log n) with a node allocation about every 11 items, and k sharing readers push and pop under one lock.

**Identical subscriptions share one `Core`.** Today every `subscribe` builds its own watch, `Core` and network task (`:367-435`), though `fava-events` already shares their filters (one matcher entry).
- **Sharing.** `Subscriptions` keeps `holders: HashMap<RequestKey, Vec<Weak<Holder>>>`, shared by its clones. `subscribe` hashes the request's static parts and walks that bucket for a live `Holder` whose live inputs match. If one matches, the new `Subscription` shares its watch, `Core` and network task, and keeps its own reader.
- **A miss.** `subscribe` opens the watch (one store query) and builds the `Core` outside the `holders` lock, then takes the lock to share or insert. If another `subscribe` inserted a matching `Holder` meanwhile, it shares that one and drops its own watch and `Core` before any REQ. The network task and REQs start only after the insert. A `Holder` is inserted only once its watch is open, so a sharing `subscribe` always returns holding the current matches. Losing the race costs one store query and no REQ.
- **Dead entries.** `Holder::drop` removes its own `Weak` (`Weak::ptr_eq`) and an emptied bucket, and tolerates a `Weak` that was never inserted. The network task ends when the last `Holder` goes (`:862-864`).
- **`RequestKey`**, private, derives `Eq` and `Hash` over the static parts: each filter's static `Filter` and which fields are live; routed, `From` or `OnlyFrom`; the event references.
- **Live inputs match within the bucket:** each filter's live fields, the `From` or `OnlyFrom` relays, and the unsigned-publications input.
  - A live that is closed (`Live::is_closed`, `crates/fava-live/src/lib.rs:584-590`), such as `Live::fixed`, can never change, so it matches by value.
  - An open live matches only the same view, by `Live::ptr_eq`, never by its current value.
- **`Live::ptr_eq(&self, other: &Live<T>) -> bool`**, in the style of `Arc::ptr_eq`: "true when both are the same view; false says nothing about the values". It compares the view's shared state (`crates/fava-live/src/lib.rs:332-345`) and returns nothing storable.
- **What shares.** `Live::map` builds a new node on every call (`crates/fava-live/src/derived.rs:181-187`), so two `map` calls over one open source do not share; code that wants sharing derives once and passes that handle. A derived view over closed inputs is closed (`:175`) and matches by value. `Live::derived([], f)` is closed from the start, so matching it by value relies on `compute` reading only its inputs (`:157-161`); `Live::derived`'s doc gains that note.
- **One event, k identical subscriptions:** 1 watch delivery, 1 `sync` that applies it, then k reader pushes, k wakes and k pops, serialized under the one `Core` lock.
- **Scope.** The key has no scope fields; `scoped-operations` must add them.

### 7. The facade

- **`Fava::accept(event) -> Result<(), AcceptError<S::Error>>`** calls `events.accept(&[Delivery { event: Arc::new(event), source: Source::Local }])` and returns its one result. It takes no source: today's `Option<RelayUrl>` records relays that never sent the event (Why), and RelayHints routes to them.
- **`Fava::events()` is removed.** Through it one call forges a source: `fava.events().accept(&[Delivery { source: Source::Relay(x), .. }])`. What callers read through it moves to:
  - `Fava::watch(filters) -> Result<Watch, S::Error>`;
  - `Fava::query(filters, sources)` and `Fava::count(filters, sources)`.

  Each calls the `Events` method of the same name. Sources reach `fava-events` only through `EventAcceptor`, from relays and `fetch-events`.
- **Publications.** `accept_one` calls `events.accept` with one `Source::Local` delivery and maps the one result as `save-before-delivery` decision 4 does.
- **Outbox** watches with `fava.watch(..)` in `new`, and opens its lookups as replies-only REQs (dependency on `relay-subscription-sharing`).
- **RelayHints** keeps one watch, from `fava.watch(vec![])` in `new`, which runs inside the `Fava::routers` closure (`crates/fava/src/lib.rs:102`). It keeps a count per referenced id:
  - `open` adds the request's ids and, when any is new, refilters once to `Filter::new().ids(..)` over every id an open route references;
  - dropping a route's work (`crates/fava-routing/src/lib.rs:425-445`) removes its ids and refilters once when any count reaches zero, with `vec![]` when none remain, never `Filter::new().ids(∅)`, which nostr matches as every event;
  - both refilter while holding the counts mutex, so concurrent opens and closes register their id sets in the order they changed the counts;
  - a failed refilter leaves the counts as they are, and the next open or close refilters to the full set;
  - `routes()` reads each referenced id's sources from `Watch::current()`. As today, a route's hints are the sources the event had when it was reported.
- **Tests and examples** that hold `fava.events()` use `fava.watch`, `fava.query` or `fava.count`, or the `Events` their assembly holds (`crates/fava-router-hints/tests/routed_reads.rs:50`, the unit test at `crates/fava/src/lib.rs:704`).

### 8. API, after `save-before-delivery` and after this change

| After `save-before-delivery` | After this change |
| --- | --- |
| `Events::accept(event, source) -> Result<(), AcceptError<S::Error>>` | `Events::accept(&[Delivery]) -> Vec<Result<(), AcceptError<S::Error>>>` |
| `Watch::current() -> &[EventRecord]`, the opening's matches | `Watch::current() -> OrdMap<EventId, EventRecord>`, what the watch holds |
| `Watch::drain() -> Vec<Change>` | `Watch::drain() -> Drained { changes, current }` |
| `Watch::refilter(filters)` queries the whole new filters | queries only what changed (decision 4) |
| async per-event `EventAcceptor`; private `Cache::accept` | `EventAcceptor::accept(&[Delivery]) -> Vec<EventAcceptance>`, implemented for `Events` |
| `Results::events: BTreeMap<EventId, Match>` | `Results::events: imbl::OrdMap<EventId, Match>` |
| `Live` has no view identity | `Live::ptr_eq(&self, other: &Live<T>) -> bool` |
| `Fava::events()`; `Fava::accept(event, source: Option<RelayUrl>)` | removed; `Fava::accept(event)`, `Fava::watch(filters)`, `Fava::query(filters, sources)`, `Fava::count(filters, sources)` |

Unchanged: `AcceptError`, `EventAcceptance`, `Change`, `Events::{new, with_clock, now, watch, query, count, shutdown}`, `Watch::{live, changes}`, `Results::{relays, error}`, `SubscribeError::Store`, `RelayReply`.

### 9. Workload, measurements, thresholds

**Events** come from `event-samples` (`event-cache-stores`): `tmp/bench/signed-1m.jsonl`, real payloads re-signed with fava's signer over at least 100,000 accounts, and `tmp/bench/real.jsonl` from damus and primal. Timed runs feed only events no rule removes, pending (decision 3, "Removals: pending").

**Watch mixes**, derived from the events in those files:

| Mix | Filter | Copies |
| --- | --- | --- |
| follow feed | `authors` sized for a 1–5% hit rate, `kinds [1, 6]` | 1 per simulated user |
| notifications | `#p [user]`, `kinds [1, 7, 9735]` | 1 per user |
| thread views | `#e [root]`, `kinds [1]` | 50 |
| profile watches | `authors [x]`, `kinds [0]` | 1,000 |
| reactions | `kinds [7]`, `#e` 100 note ids | 1 per user |
| group feeds | `#h [group]`, `kinds [9, 11, 12]` | 1 per group |
| live kinds | `kinds [1]`, `since` = the second it opened | 1 per user |
| identical | `kinds [1]`, `authors [a]` | 10,000 |
| huge list | `authors` 50,000, `kinds [1]` | 1 |

W ∈ {10, 100, 1,000, 10,000} is drawn from the first seven mixes; the last two run alone. Seeds use `rand::rngs::Xoshiro256PlusPlus` (`rand` 0.10.2).

**The multiplexing benchmark** is `crates/fava/tests/multiplexing.rs` (`[[test]] multiplexing`; Bazel `//crates/fava:multiplexing` in `//:all`). Each measure is an `#[ignore]` test, run with `tools/cargow test -p fava --release --test multiplexing --locked --offline -- --ignored --nocapture <measure>`.
- **Assembly.** `Fava` over the memory store, with R relays on `ChannelTransport` and no routers; subscriptions read `only_from` their relays. The workload module (task 1.1) is included by `#[path]`.
- **Relays.** A fixture task per relay answers each REQ with EOSE, then sends, on each open REQ whose filters match, the events the workload assigns to that relay, in file order. Frames are built before timing starts. The fixture records the `Instant` it writes each `EVENT` frame. How many REQs reach a relay for W subscriptions is `relay-subscription-sharing`'s, so frames per distinct event are recorded, never assumed.
- **Copies.** 25% of events, seeded, are assigned to 2–5 relays, uniformly; the rest to one.
- **Observers.** Each subscription is read by its own task in a `Subscription::next` loop, which records the `Instant` of each `Item::Event`. The expected (subscription, event) pairs come from a linear match of the workload.
- **Memory.** The binary's global allocator counts live bytes in atomics.
- **Runtime.** Timed measures run on a multi-thread Tokio runtime with `worker_threads = 4`; `benchmarks.md` records the machine's core count.
- **Counters.** The matcher's entry and check counters, the wake counter and `verification_attempts` are `#[cfg(test)]`, so operation counts are asserted in unit tests and never read by these benchmarks. `fava-events` counts only its own work; it counts no store calls.
- **Noise margin.** A measure compared with a baseline runs the baseline twice. "Within the margin" means within 10% of the baseline, or within the spread between its two runs if that is larger.
- **Relay dependency.** A measure that starts at a relay frame includes the relay pipeline, which `relay-subscription-sharing` owns. Each such threshold says what it assumes of that change.
- **Pending.** Every threshold below covers added events. What removals cost (decision 3, "Removals: pending") joins them once that decision is made.

**What the store costs.** In `save-before-delivery` every accepted event costs a `has_event_id`, a verification when it is not held, and a save, and nothing in `fava-events` serializes accepts. Saves may still wait on each other inside the store; how, and what a save costs, belongs to each store. So the thresholds use two numbers measured once, on the memory store with 50,000 stored events and no watch open, under "Before, on master" (task 1.5), and recorded in `benchmarks.md`:
- **`s₉₉`** and **`a₅₀`**: the p99 and p50 of `Fava::accept` returning for a new note: its `has_event_id`, verification and save. They hold no matching or delivery, which this change replaces.

Matching and delivery enter the thresholds only as this change's own budgets: at most 50 µs for the matcher probe of one event (the secondary matcher threshold) and 1 µs per holder (decision 3).

| Measure | Inputs | Numbers | Threshold | Derivation |
| --- | --- | --- | --- | --- |
| `fan_in` | R ∈ {1, 10, 50}; W = 1,000 from mixes 1–7, each on all R relays; 100,000 distinct events from `signed-1m.jsonl`, with and without copies | distinct events/s and delivered pairs/s, from the first frame to the last delivered pair; frames/s and frames per distinct event, recorded. At R = 1 without copies, distinct events/s on 1, 2 and 4 Tokio worker and blocking threads, recorded with no threshold | without copies, distinct events/s at R = 50 no lower than at R = 1, within the margin; at R = 10, frames/s with copies no lower than without, within the margin | **Unchanged thresholds.** Frames per distinct event depend on how many REQs `relay-subscription-sharing` sends for W subscriptions, and both thresholds hold for any such count, because each compares runs on one assembly. Without copies every relay holds all W subscriptions, so frames per distinct event are equal at every R. Each distinct event takes the same steps at every R: verification and delivery run on its relay's pipeline, its save is the same store work however the stream is spread, and nothing in `fava-events` serializes them, so more relays add no work per event. A copy of a held event costs a `has_event_id` and its share of a save, with no verification and no delivery (`save-before-delivery` decision 2), so it costs `fava-events` no more than a first frame; a copy of a new event arriving before its first save returns is verified on its own pipeline, like a first frame. Assumes (`relay-subscription-sharing`): a frame's relay-side work does not grow with the number of replies-only REQs holding the subscription. |
| `fan_out` | one event matching k ∈ {1, 100, 10,000} subscriptions; W = 10,000 open, the rest from mixes 1–7 matching nothing; 1,000 events per k, one at a time. Runs, all through `Fava::accept`: shared, k `identical` subscriptions each built with `only_from(Live::fixed(set))` made per call, sharing one `Core` by closed value; shared handle, the same k built from one open `Value`'s `Live` cloned to all; unshared, k distinct `live kinds` subscriptions, k `Core`s; each run again with every subscription's results clone held over 100 results. Also, recorded only, the shared run as one `EVENT` frame from one relay. Throughout, a thread accepting non-matching events | `accept` call to the last observer's `next()`: p50, p99; `accept` return; cost per extra subscription between k = 100 and k = 10,000; the non-matching accepts' p99 and max; the frame run's frame to last `next()` | shared run without held clones: p99 ≤ 10 ms at k = 10,000. Unshared run without held clones: p99 ≤ **136 ms** at k = 10,000, a ceiling. In both, the cost per extra subscription from k = 100 to 10,000 within the margin of its cost from k = 1 to 100. The frame run has no threshold here | **Thresholds on the `Fava::accept` path**, so they measure only `fava-events` and `fava-subscriptions`; the frame run's extra time over the shared run is `relay-subscription-sharing`'s, recorded for it. **Shared, 10 ms, never re-derived.** One event costs its own accept (≤ `s₉₉`); inside the store, a wait for at most one concurrent save (≤ `s₉₉`); then one watch delivery and one `sync` (≤ 50 µs), and k reader pushes, wakes and pops under the one `Core` lock. A non-matching accept running alongside delivers on its own thread and holds nothing this delivery waits on. That leaves (10,000 µs − 2·`s₉₉` − 50 µs) / 10,000 per reader. The threshold holds while that budget is at least 0.95 µs, that is while `s₉₉` ≤ 225 µs. An `s₉₉` above 225 µs is a `save-before-delivery` regression, reported by task 1.5 and fixed in that change, never absorbed by loosening this threshold. **Unshared, a computed ceiling.** 10,000 watch deliveries at the 1 µs per-holder budget (10 ms, decision 3) plus 10,000 `sync`s at ≤ 50 µs on 4 workers (125 ms) gave 135 ms with no slack. The event's own accept (≤ `s₉₉`) and one concurrent save (≤ `s₉₉`) add 2·`s₉₉`, at most 450 µs, since task 1.5 stops above 225 µs; rounded up, 136 ms. |
| `observer_latency` | W ∈ {10, 1,000, 10,000} at R = 1, single events; W = 10,000 from mixes 1–7 at R = 10, bursts of D = 500 and D = 5,000 distinct events with copies; batch head: 100 times at W = 10,000, R = 1, a relay sends 1,000 events in one burst, and only the first matches a subscription | frame to `Item::Event` per delivered pair, from the event's first frame: p50, p99, max; for the batch head, frame to the first event's `Item::Event` | single events: p99 ≤ 10 ms. Batch head: p99 ≤ **10 ms**. Bursts: p99 ≤ **10 ms + D·(a₅₀ + 50 µs) + P·1 µs**, within the margin, where P is the burst's expected delivered pairs from the workload's linear match and `a₅₀` the fixed value recorded under "Before, on master" (task 1.5) | **Single events, unchanged.** An item within 10 ms lands in the next 60 Hz frame (16.7 ms) with 6.7 ms left to render it; the api-performance spike set the same budget (`spikes/api-performance/PLAN.md:94`). The store adds at most `s₉₉`; the threshold stays while that is at most 1 ms, a tenth of the budget. **Batch head.** The pipeline passes at most `MAX_BATCH` = 64 events per accept (decision 5), and a batch's events are delivered after its save, so the first event waits for at most 64 verifications and one save of 64: at most 64·`a₅₀`, which is 4.8 ms at the 75 µs limit task 1.5 checks. With its matcher probe (50 µs), one watch delivery and one `sync` (50 µs), the 10 ms budget holds. If `a₅₀` exceeds 75 µs, task 1.5 lowers `MAX_BATCH` to ⌊4.8 ms / `a₅₀`⌋ and records the derivation; the 10 ms is not loosened. **Bursts.** A pair waits for the events ahead of it: those on its own relay's pipeline, verified, saved and delivered in turn, and the saves of other relays that serialize with its own inside the store. Summing all D events as if serialized gives a ceiling: at most D·(`a₅₀` + 50 µs) + P·1 µs for store work, verification, matcher probes and deliveries, plus 10 ms for the item's own path. A flat 10 ms is not asserted: at D = 5,000 over R = 10, one pipeline's 500 events already carry 500 × 50 µs = 25 ms of matcher budget. `a₅₀` is measured once, with no watch open, on `save-before-delivery`'s single accept, and is not taken from the run being judged, which would let a slower accept raise its own bound. Exceeding the ceiling means batching made an event's store work slower than a single accept's, a probe or delivery broke its budget, or a burst couples beyond serialization. Assumes (`relay-subscription-sharing`): a frame reaches `EventAcceptor::accept` in a time that does not grow with W, since subscriptions hold only replies-only REQs. |
| `slow_observer` | the W = 10,000, R = 10 burst run: (a) as is, twice; (b) plus a `live kinds` subscription whose reader yields one item and stops while a task reads its `live()` after each burst, and a `flat_map` value never read; (c) plus a reader that sleeps 100 ms per item | the other observers' p99 and max; distinct events/s; the stalled readers' queued items and bytes | in (b) and (c), the others' p99 no higher than (a)'s, and events/s no lower, within the margin | **Unchanged.** A stalled reader costs one queue update per change, adds no store work, holds nothing an accept waits on, and nothing waits on it, so a larger difference means a coupling. The relay path is the same in (a), (b) and (c), so its cost cancels. Assumes (`relay-subscription-sharing`): a stalled subscription reader holds no relay-side event queue, since its REQs are replies-only. |
| `memory` | during `fan_out`'s accept runs at k = 10,000, shared and unshared, sampled before subscribing, after W = 10,000 open with empty results, and after the event is delivered. Then, with each subscription's `live()` read after each step, a stalled run and a twin run whose readers keep up: 100 more matching events. A stalled-together run: 1,000 `flat_map` values never read and 1,000 stalled readers on one shared `Core` through 5,000 items of churn, then all read | bytes per subscription, shared and unshared; bytes per held event per watch and per `Core`; bytes per queued item, as (stalled run's live bytes − twin's) / queued items; in the stalled-together run, the longest `Core` lock hold during churn, and live bytes after all have read minus the twin's | bytes per queued item ≤ 2 × `size_of::<Entry>()` + 94 B; stalled-together, after all have read, live bytes minus the twin's ≤ 1,000 × (4 × `size_of::<Entry>()` + 94 B) | **Unchanged**, from the queue structures (decision 6), which neither saves nor relay REQ handling touch. A slab entry is an `Item` plus two links, so `size_of::<Entry>()` = `size_of::<Item>()` + 16 B, rounded up by alignment. A stalled reader's slab grows only by doubling, to at most 2 × its peak unread entries. A reader's own pops rebuild at 2 × its live entries once capacity exceeds 4 × them. A queued `Match` clones an `Arc`. The unread index maps a 32 B `EventId` to an 8 B key with 1 control byte, at most 7/8 full and doubling, so at most 41 B / (7/16) ≈ 94 B per item. The twin run cancels everything else, relay state and the stores' id caches included. Per-subscription bytes, which include relay-side state owned by `relay-subscription-sharing`, and per-held-event bytes are recorded with no threshold. The add-and-delete run waits for the pending removal decision. |

**Before numbers**, under "Before" (`ef6e1f5`, task 1.2) and "Before, on master" (task 1.5, after `save-before-delivery` and `relay-subscription-sharing`) in `benchmarks.md`: `fan_in`, `fan_out` and `observer_latency`, asserting no threshold, and under "Before, on master" also `a₅₀` and `s₉₉`, measured with no watch open, the fixed inputs of the thresholds. The matcher's linear scan and `overlay_reference` give the secondary "before" numbers.

**Secondary benchmarks** (`#[ignore]`, release):
- **matcher:** time per event against W, indexed and linear;
- **ingest:** `accept` bursts of 500 and 5,000 at W = 10,000 over the memory, redb and SQLite stores, recording the time per batch of `MAX_BATCH`;
- **subscription:** a one-event update and a results read at 10,000 results.

**Secondary timing thresholds**, asserted when those benchmarks run, all unchanged, since none includes store or relay work: matcher p99 ≤ 50 µs per event at W = 10,000; subscription update ≤ 50 µs; results read ≤ 1 µs.

**Build-failing thresholds** (deterministic counts of `fava-events`' and `fava-subscriptions`' own work: verifications, matcher checks, deliveries, wakes and reader pushes), multiplexing first:
- **one event from five relays:** five batches holding N from five relays, accepted from five threads released by one `Barrier`, with 100 matching watches: each watch drains exactly one `Added(N)` (`fava-events` unit test, which reads no sources); `query` returns N with five sources (`crates/fava-events/tests/batch.rs`). Seeded: 10,000 distinct events, 25% in 2–5 copies, accepted in order from one thread: 10,000 signature verifications. End to end (`crates/fava/tests/multiplexing.rs`, not ignored): five relays send N, then EOSE, to 100 subscriptions; each reader yields N once and every relay's EOSE, and the next item is a second note one relay sends. The end-to-end part cannot see a double delivery, because `sync` emits no item for a match equal to the one shown (`crates/fava-subscriptions/src/lib.rs:555-557`); the unit count is authoritative;
- **the batch head:** a relay sending 1,000 events reaches the acceptor in batches of at most 64, and the first event is yielded before the 65th is accepted;
- **k identical subscriptions:** for k ∈ {1, 100, 10,000}, one accepted event gives 1 watch opened, 1 watch delivery, 1 `sync` that applies a change and k reader pushes, and each subscription yields the event once. Two subscriptions over two different `Value`s holding equal sets open 2 watches; two over `Live::fixed` with equal sets share. Subscribing and dropping 10,000 distinct requests leaves `holders` empty;
- **k holders:** k ∈ {1, 100, 10,000} watches sharing a filter, beside 10,000 profile watches that do not match: one matching event queues exactly k changes, with 1 check; the same event from a second relay queues none;
- **a stalled reader**, pending (decision 3, "Removals: pending") (`crates/fava-subscriptions/tests/stream.rs`): 1,000 seeded steps of notes, kind-0 replacements and deletions. Subscription A is read by `next()` after each step; B, on the same request, yields one item and stops while its `live()` is read after each step; a third subscription's `flat_map` value is never read. A's items equal, in count and order, those of the same run without B and the third. B, resumed and read up to a final sentinel note, yields items that turn what it had yielded into its current results, and no more of them than its results at its last read, plus its results now, plus its reply items;
- 10,000 profile watches on distinct authors: a note by one makes 1 check and 0 deliveries;
- 10,000 identical filters: 1 entry and 1 check;
- 1,000 live-kinds watches with distinct `since`: 1 entry and 1 check;
- a 50,000-author filter and an outsider's event: 0 checks;
- the W = 10,000 mix: checks ≤ 1% of linear;
- a subscription with 10,000 results: one note recomputes 1 id.

**Differential and concurrency tests:**
- matcher against a linear scan;
- refilter queries against a full requery, for filters without `limit`;
- incremental sync against `overlay_reference`.

### Complexity

W = watches, t = indexed tags of an event, c = entries under its values, R = results, U = unsigned publications, B = events in a burst.

| Path | After `save-before-delivery` | After this change |
| --- | --- | --- |
| accept a burst of B from one relay | B saves | ⌈B / 64⌉ saves |
| match one delivered event | O(W · F) | O(1 + t) lookups + c checks + O(watches matched) |
| deliver one event to k holders | O(W · F) checks + k queue pushes | O(k log R) and k coalescing wakes |
| filters equal but for `limit`/`since`/`until` × k | k checks | 1 check, k bound comparisons |
| refilter that adds values | the whole new filters queried | the added values queried |
| refilter that only narrows | one store query | none |
| one event for k identical subscriptions | k watches, k syncs, k results rebuilt | 1 watch delivery, 1 `sync`, k reader pushes and pops under one `Core` lock |
| changes kept for a reader that stops reading | every change since it last read | at most one per event in its view or shown now, plus reply items |
| subscription sync after one change | O(R log R + U) + materializing | O(log R), + O(U) only when unsigned changed |
| read results | O(R) | O(1) |

Removal costs wait for decision 3's pending part. What a save costs is `save-before-delivery`'s and each store's own. Per-event duplication that remains: the watch's `current` and the `Core`'s `shown` each copy a path for the same event.

## Risks / Trade-offs

- **[A batch's events wait for the batch]** → An event is delivered only after its batch's verifications and save. `MAX_BATCH` = 64 holds that under half the item budget at `a₅₀` ≤ 75 µs on the memory store (decision 1); a redb save of 64 events can take several milliseconds on its own, so the batch head is asserted on the memory store and recorded for the others by `ingest_bench`.
- **[Thresholds depend on two measured numbers]** → `a₅₀` and `s₉₉` are measured once on master before this change, with no watch open, and recorded, so no run judges itself and none includes the matching this change replaces. `fan_out`'s shared threshold is never re-derived: an `s₉₉` above 225 µs is a `save-before-delivery` regression, fixed in that change.
- **[A failing save fails its whole batch]** → Every delivery in the batch returns `Store`, and nothing is delivered for it.
- **[The watch-side removal path is undecided]** → Removals, their costs, and the requirements, counts and tests that depend on them are not specified yet (decision 3). The tasks that implement them wait for the decision.
- **[A request change holds its `Core` lock across a store query]** → That `Core`'s readers, results and replies wait for one query; accepting and other `Core`s do not. Today `sync` does the same (`crates/fava-subscriptions/src/lib.rs:526-536`).
- **[`subscribe` runs its store query on the caller's thread]** → As today, for every store. With redb or SQLite, a `subscribe` called from async code blocks a worker for one query.
- **[Losing a `subscribe` race costs one store query]** → No REQ is made and the losing watch is dropped (decision 6).
- **[A watch's record keeps the sources it had when reported]** → A later copy's relay reaches the store, not held records. RelayHints routes to the relays known when an event was reported, as today; `fava.query` gives every source.
- **[Some copies are verified again]** → A copy arriving before its event's first save returns, and every copy of a refused event, costs one verification on its own pipeline, never a wrong answer or a second delivery.
- **[An observer that stops reading keeps memory]** → A subscription reader keeps at most one item per event plus reply items, and a watch at most one change per event (decisions 3 and 6). There is no backpressure, by choice. `slow_observer` and `memory` measure it.
- **[Under `cache: false`, a subscription misses events a relay already sent]** → Its first matches come from the store, and a replies-only REQ takes no events, so with the cache off a subscription reusing an open REQ misses what that REQ already received. This is an open question for `scoped-operations`; this change does not answer it.
- **[A live input that computes a new value on every read, such as a `since` taken from now, never shows EOSE]** → Each read applies a changed request with a new number, so every reply is refused. Today such a request already rebuilds its REQs on every pass, because each value gives a new `filter_key` (`:868-872`, `:909-933`). Apps fix a `since` once.
- **[Sharing ignores scope]** → `RequestKey` has no scope fields; `scoped-operations` must add them.
- **[`scoped-operations` was planned against this change's earlier plan]** → Its design lists `View::events() -> &Events<C>` with `accept(deliveries, cache)` and `update`, `cache()` and `cache_error()` (`openspec/changes/scoped-operations/design.md:109-113`, `:121-124`), and `fava_subscriptions::open` (`:191`). None exists after this change, and `Fava::events()` is removed, so `scoped-operations` must be revised. This change does not edit it.
- **[`outbox-lookup-memory` stops if `SubscribeError::Store` is reachable]** → Its task says so (`openspec/changes/outbox-lookup-memory/tasks.md:27`). `SubscribeError::Store` stays, because a watch's store query can fail, so that check must change there. This change does not edit it.
- **[Timing thresholds vary by machine]** → Build-failing thresholds are operation counts only.
- **[`fan_in` cannot see relay REQ caps]** → It runs against an uncapped fixture. Real relays cap REQs per connection (nostr-rs-relay 0.8.12 at 32, `src/conn.rs:57`; fava2's NIP-29 fixture at 10, `examples/crates/e2e-support/live/run-supervised.py:275`). How many REQs fava sends is `relay-subscription-sharing`'s; cap handling is the queued change `relay-subscription-limit` (pad `fava2/loose-ends`, `notes-client-capabilities.md:1378`, queue item 18b).
- **[Verification may limit one relay's throughput]** → Each batch is verified in its pipeline's blocking task, so one relay's events verify on one core. `fan_in` records R = 1 on 1, 2 and 4 cores; verification is parallelized within a batch only if those runs show it limits R = 1.
- **[Tasks 1.1–1.3 were built before `save-before-delivery`]** → Task 1.5 carries them onto master, migrating only what the earlier changes' APIs need, and records "Before" again, so "After" is compared with a baseline that already has the new store contract and shared relay subscriptions.
