## Context

See proposal.md for why. Today, on top of the uncommitted `ordered-routers` change:

- **Relays.**
  - `Relays` takes a URL on every call: `read`, `send`, `document` (`crates/fava-relays/src/autonomous.rs:699`, `:746`, `:802`). Reads expose `RelayReadState` with a 7-step phase, attempts and history (`:311-446`).
  - A received event is stored through `Events::accept` before the read reports it (`:1351-1382`), and `EOSE` waits behind pending stores (`:1238-1246`).
  - REQs are grouped in `req.rs`: a 20 ms window merges equal filters and filters that differ only in `authors`, and a later consumer joins a sealed group only if it is covered (`req.rs:7`, `:125-145`, `:287-351`).
  - Frames are fava's own `InboundFrame`/`OutboundFrame` (`autonomous.rs:57-78`, `:199-210`). `decode` rejects anything but EVENT/EOSE/CLOSED/OK/AUTH (`:169`), and the WebSocket adapter turns that into a transport error that interrupts the connection (`fava-transport-websocket/src/lib.rs:147-150`, `connection.rs:660-676`).
- **Events.**
  - A change is a revision bump on a `watch`; readers re-read `current()` (`crates/fava-events/src/lib.rs:848-852`).
  - Each commit computes `affected_ids`, the accepted id plus the symmetric difference of the visible sets (`:1235`, `:1290`), but does not say which ids were added and which removed.
  - Replaced versions stay stored but hidden (`:1386-1389`, `:1487-1492`). Deletions persist as facts (`:1409-1486`), and expiry runs on a timer (`:1294-1330`).
  - `EventRecord` keeps each event's relay occurrences (`:48-67`). `EventsSnapshot::query(filters, occurrences)` answers filters, including `search` as a substring match (`:179-232`).
- **Subscriptions.**
  - Every change re-derives the whole query against the full store (`crates/fava-subscriptions/src/lib.rs:1466-1507`).
  - Pending publications are hand-matched into a separate projection (`:2110-2192`).
  - `search` is rejected (`:733-750`).
- **Queries.**
  - `fava-queries` (1,187 lines) is the only way to compose.
  - `fava-routing` uses only its `RoutedRead` (`crates/fava-routing/src/lib.rs:10`, `:23-28`).
  - `fava-follows` and `fava-simple-groups` return `Query` values (`fava-follows/src/lib.rs:11-19`, `fava-simple-groups/src/lib.rs:225-263`).
- **Live values.** `fava-live` has no derivation; `Live<T>` is shared state plus a `watch<()>` wake (`crates/fava-live/src/lib.rs:6`, `:92-100`, `:319-445`).
- **Publications.** The timestamp is chosen when signing starts (`crates/fava-publications/src/lib.rs:1970-2027`, then `nostr` `builder.rs:151` `unwrap_or_else(Timestamp::now)`), so an unsigned publication has no event id.

## Goals / Non-Goals

**Goals:**
- one source of subscription results, the cache (plus unsigned publications); relays only bring events into it;
- work proportional to what changed: a new event is matched against watches; a changed live field is diffed;
- composition as ordinary code over live values, with no value ever mixing old and new inputs;
- one relay handle per URL whose verbs report what the relay said.

**Non-Goals:**
- the store's cost per accept. Each accept clones the snapshot and rebuilds every index (`fava-events/src/lib.rs:1233`, `:1460-1520`), and redb re-encodes the snapshot (`fava-event-store-redb/src/lib.rs:205-209`). That is a separate change.
- NIP-77 negentropy;
- relay ranking;
- publication state types, delivery messages, signing-request states (`simplify-states`);
- provenance filtering: which relay a cached event was seen on does not decide whether it matches (see decision 7).

## Decisions

### 1. Crates and dependencies

```text
fava ─► fava-subscriptions ─► fava-routing
     │                     ├► fava-relay-pools ─► fava-relay ─► fava-events ─► fava-live
     │                     └► fava-publications ─► fava-relay-pools
     └► fava-relay-pools
fava-transport-websocket ─► fava-relay
fava-follows, fava-simple-groups, fava-router-* ─► fava      (ordinary users, like apps)
```

`fava-queries` is deleted; `RoutedRead` moves into `fava-routing` unchanged. `fava-events` gains a `fava-live` dependency so watches expose `Changes` to routers. `fava`'s unit tests that use `fava-simple-groups` move to `crates/fava/tests/`, because simple-groups now depends on `fava`. This is the same reason the router tests moved.

### 2. The relay handle

```rust
// fava-relay-pools
impl RelayPool {
    pub fn relay(&self, url: RelayUrl) -> Relay;
    pub fn shutdown(&self) -> impl Future<Output = ()> + Send + 'static;
}

// fava-relay
impl Relay {
    pub fn url(&self) -> &RelayUrl;
    pub fn connected(&self) -> Live<bool>;
    pub fn req(&self, filters: impl IntoIterator<Item = Filter>) -> Req;
    pub fn search(&self, text: &str, filters: impl IntoIterator<Item = Filter>) -> Req;
    pub fn count(&self, filters: impl IntoIterator<Item = Filter>) -> impl Future<Output = Result<Count, String>>;
    pub fn send(&self, event: Event) -> impl Future<Output = Option<Sent>>;  // None only if fava shuts down first
    pub fn nip11(&self) -> Live<Option<Result<RelayDocument, String>>>;
    pub fn notices(&self) -> Notices;                 // yields String
}
pub enum ReqItem { Event(Arc<Event>), Eose, Closed(String) }   // Req::next().await -> Option<ReqItem>
pub struct Count { pub count: u64, pub approximate: bool }
pub enum Sent { Accepted { message: String }, Refused { message: String } }
pub struct RelayDocument { pub fields: JsonValue, pub self_key: Option<PublicKey> }
```

- **Streams:** `Req` and `Notices` have `async fn next` and implement `futures_util::Stream`, which is already a workspace dependency.
- **Demand:** every `Relay`, `Req`, `Notices`, and pending `count` or `send` future holds the relay. The pool keeps a weak handle per URL, so the relay and its connection close when the last of them drops. One actor per connection writes what is wanted and routes what the relay answers; it reuses the connect, backoff and AUTH logic of `fava-relays`.
- **Connected state:** `connected` is the single connection fact.
- **Private details:** attempts, backoff, AUTH steps and grouping stay inside the relay.
- **Where the verbs come from:** `search` is `req` with `Filter::search(text)` on each filter. `count` sends NIP-45 `COUNT` under its own subscription id and resolves on the `COUNT` answer or `CLOSED`. A dropped connection resends it, and the reply timeout gives `Err("no answer")`.
- **Frames:** `InboundFrame` gains `Notice(String)` and `Count { subscription, count, approximate }`, and `OutboundFrame` gains `Count { subscription, filters }`. `decode` returns `Ok(None)` for a message type it does not know, and the WebSocket adapter skips it, so a NIP-77 or future message no longer breaks the connection.
- **Sends:** after a drop or overflow following the write, the send writes again on the next ready connection. On the reply deadline it writes again on the same connection. An `auth-required:` answer is met with AUTH and a resend. If AUTH can't be done, the send is refused with the relay's message.
- **When to authenticate:** a relay's challenge is answered as soon as the policy agrees, not only after a refusal: some relays leave events out for unauthenticated connections without saying so. After AUTH succeeds, every open REQ is sent again. Without a send to authenticate for, the relay's connection asks the policy only when it has REQs or counts open. If the policy declines to choose an account, it is not asked that again on that connection, though a send can still authenticate as its author. An author the policy declined (or that could not be signed for) has its sends refused with the relay's message: they are not moved to another connection, and the policy is not asked about that author again until the relay reconnects. The decline covers only that author; the connection can still authenticate for reads or another author. A new challenge from the relay replaces the one being answered: an AUTH prepared or sent for the old challenge is dropped and the new one is answered. A challenge that arrives after AUTH succeeded is not answered: the connection is already authenticated.
- **Which connection authenticates:** a connection authenticates as one account. A REQ or count that needs AUTH uses the account the policy chooses. A send must be authenticated as its author: if the relay's connection has no identity yet, it authenticates as that author. Only a send by a different author gets a connection of its own.
- **NIP-11:** the pool keeps one document per URL. The fetch runs when first asked for and after each new connection, never on a timer, and holding the `Live` holds no connection claim. `fava-queries`' copy of `RelayDocument` goes away with the crate.

*Alternative rejected:* one crate with a handle. It keeps aggregating demand and running one relay in the same owner, against the documented `fava-relay-pools -> fava-relay` split (`docs/architecture/resource-demand.md:34-36`).

### 3. How a REQ yields events

- **Order:** the read loop already stores before it reports (`autonomous.rs:1351-1382`). A `Req` yields each event after its store completes, in arrival order, and `EOSE` stays queued behind pending stores as today.
- **Invalid events:** events that fail verification or don't match the filters are dropped as today.
- **Joining:** a `Req` that joins an open wire REQ is first given the events already received. They are read from the cache with `EventsSnapshot::query(filters, Some({relay}))`: events that relay sent that match. After that come `EOSE`, if the wire REQ already had it, and then live traffic.

**Growing without fetching again.** The grouping in `req.rs` gains two moves:

- **Difference REQ:** when a new consumer's filter equals an open wire REQ's filter except for added values in one set field, the relay opens a wire REQ for only the added values and attaches the consumer to both.
- **Merge after EOSE:** when a connection holds several wire REQs of the same shape (equal apart from one set field) and all of them have sent `EOSE`, the relay replaces them with one wire REQ. It carries the union of the values and `since` set to the moment of the merge. Readers see no second EOSE and no repeated events from a merge. The count of wire REQs therefore stays bounded by the number of filter shapes, not by the number of changes.

*Alternative rejected:* deltas at the subscription level (one routed "slice" per change). Slices pile up forever and can exceed a relay's subscription limit. Grouping is already the relay's job.

### 4. Watching the cache

- **Added and removed:** `Events` splits each commit's visible-set difference into added and removed ids; the data is already computed at `lib.rs:1235` and `:1290`.
- **Watch registry:** `Events` keeps a registry of watches, each with its filters and a queue.
- **After each commit:** still under the transition lock, so every watch sees commits in order, `Events` matches the added events against each watch's filters. It queues those matches, and the removed ids that watch has reported. The wakes are sent after the lock is released.
- **Changing the filters:** `Watch::refilter` runs the new filters against the store under the same lock, and queues the matches it had not reported and the removal of reported events that no longer match.
- **No gap at creation:** a watch is registered under the same lock as the snapshot it starts from, so no change falls between its initial matches and its queue.

```rust
impl<S: EventStore, C: Clock> Events<S, C> {
    pub fn watch(&self, filters: Vec<Filter>) -> Result<Watch, S::Error>;
}
pub enum Change { Added(EventRecord), Removed(EventId) }
// Watch::current() -> the matches it started with; Watch::drain() -> Vec<Change>;
// Watch::changes() -> fava_live::Changes
```

`limit` applies to the initial matches only, as NIP-01 does for REQs. This is the feed the owner model asks for: the queue belongs to `Events`, and each watch holder drains its own.

*Alternative rejected:* a cursor into the bounded change log (`retain_changes`, 256 entries, `lib.rs:295`). It needs a full re-query when the cursor falls behind, and it still lacks the added/removed split.

### 5. Subscriptions

```rust
pub struct LiveFilter { /* a Filter whose set fields may be live */ }
impl From<Filter> for LiveFilter {}
impl LiveFilter {
    pub fn ids(self, ids: Live<BTreeSet<EventId>>) -> Self;
    pub fn authors(self, authors: Live<BTreeSet<PublicKey>>) -> Self;
    pub fn kinds(self, kinds: Live<BTreeSet<Kind>>) -> Self;
    pub fn tag(self, tag: SingleLetterTag, values: Live<BTreeSet<String>>) -> Self;
}
pub struct Request { /* LiveFilters + where to read */ }
impl Request {
    pub fn new(filters: impl IntoIterator<Item = impl Into<LiveFilter>>) -> Self;
    pub fn from(self, relays: Live<BTreeSet<RelayUrl>>) -> Self;       // routing plus these
    pub fn only_from(self, relays: Live<BTreeSet<RelayUrl>>) -> Self;  // these, no routing
    pub fn event_references(self, references: impl IntoIterator<Item = Nip19Event>) -> Self; // relay hints for routers
}
// From<Filter>, From<LiveFilter>, From<[F; N]>, From<Vec<F>> for Request

impl Fava { pub fn subscribe(&self, request: impl Into<Request>) -> Result<Subscription, SubscribeError>; }

impl Subscription {
    pub async fn next(&mut self) -> Option<Item>;
    pub fn live(&self) -> Live<Results>;
    pub fn flat_map<U: Ord + Clone + Send + Sync + 'static, I: IntoIterator<Item = U>>(
        self, f: impl Fn(&Match) -> I + Send + Sync + 'static,
    ) -> Live<BTreeSet<U>>;
}
pub enum Match { Signed(Arc<Event>), Unsigned(EventId, Arc<UnsignedEvent>) }  // id(), pubkey(), kind(), created_at(), tags(), content(), is_signed()
pub enum Item { Event(Match), Removed(EventId), Eose(RelayUrl), Closed { relay: RelayUrl, message: String } }
pub struct Results {
    pub events: BTreeMap<EventId, Match>,
    pub relays: BTreeMap<RelayUrl, RelayReply>,
    pub error: Option<String>,        // last failure reading the cache, cleared by the next good read
}
pub struct RelayReply { pub eose: bool, pub closed: Option<String> }
```

- **A live field replaces its fixed counterpart.** For a union, the app builds the union as a live value (`zip` + `map`).
- **Search is refused.** `SubscribeError::Search` is returned when any filter carries search text, and store failures give `SubscribeError::Store`.

**One update step, `sync`, run on read and on signal.** A subscription keeps:

- the concrete request it last applied, with the live fields' values;
- its cache watch;
- its results;
- its per-relay replies;
- its route;
- its `Req`s;
- one item queue per reader: `next`, and each `flat_map`.

`sync` works in two steps:

1. It reads every live input without holding the subscription's lock.
2. Under the lock, if those inputs are newer than what was applied, it applies them:
   - When the request changed, the watch is refiltered: the cache reports the matches the new request adds and the removal of those it no longer selects. It reruns the whole new request, so with a `limit` it may also remove events that arrived later than the limit's cut.
   - Then `sync` drains the watch and applies the unsigned overlay (decision 6).

Every result change is appended to each reader queue as an `Item`.

**Who calls `sync`:**

- **Readers:** `next`, `live().snapshot()` and each `flat_map` read call it first. A read therefore reflects the current inputs even if the task has not run yet.
- **The subscription's task** wakes when a live field, the route or a `Req` signals, or when the subscription is released. Changes in the cache or in unsigned publications need no task: readers compute results themselves. The task reconciles the network:
  - If the concrete request changed, the task routes it again (`RouteRequest::read(filters, routed_read)`).
  - It computes the (relay, filter) pairs from the route plus `from` relays, or only the `only_from` relays.
  - It opens the new `Req`s and only then drops the ones no longer needed.
  - It drains each `Req`, ignoring event items (they reach results through the cache) and recording `Eose` and `Closed` per relay. A relay's `Eose` item is appended after a `sync` has drained the watch. Because the relay stored those events before yielding `EOSE`, every event it sent first is already queued ahead of the EOSE.

**`flat_map`** keeps, per event id, the values that event produced, plus a count per value. `Item::Event` replaces that id's contribution, so a signed event replaces its unsigned self. `Removed` drops it. A value leaves the set when its count reaches zero.

*Alternative rejected:* keeping a typed query language (`Query<T>` with `filter_map`/`query_map`/`collect_map`). It makes fava the evaluator of app types, forces whole-tree re-evaluation, and is the reason protocol facts (NIP-11) leaked into it.

### 6. Unsigned publications

- **Timestamp at publish.** `publish_as` sets `created_at` from the Publications clock when the input has none, before persisting (`publications/src/lib.rs:1367-1463`). The stored builder then always has a timestamp, and a restart signs the same event.
- **The unsigned set.** Publications exposes `unsigned() -> Live<BTreeMap<EventId, Arc<UnsignedEvent>>>`. It holds each publication whose event is not yet accepted by Events and did not fail, with its id computed from author, `created_at`, kind, tags and content. An entry leaves only after Events has accepted the signed event, or once signing failed. A subscription therefore sees the signed version before the unsigned one goes, and yields no removal in between.
- **The overlay in `sync`:**
  - Unsigned events are matched with the matcher that exists today (`subscriptions/src/lib.rs:2145-2192`), moved into the new code.
  - A signed event with the same id wins.
  - For replaceable and addressable events (author, kind and `d`), an unsigned event that wins by Events' own rule hides the stored one from this subscription only. The rule is newer `created_at`, then lower id (`events/src/lib.rs:1386-1389`).
- **Unsigned deletions** (kind 5) are not applied in the overlay; Events applies them once they are signed and stored.

### 7. Where to read: `from` and `only_from`

- **`from`** adds relays to the route.
- **`only_from`** reads only from the given relays and skips routing.

Both choose where to ask, not which cached events count. An app that needs "only what relay R sent" uses `relay.req` on R. Today's `OnlyFrom` also filtered the cache by occurrence. Outside tests and examples, only simple-groups' state uses it (`git grep -n only_from -- crates ':!crates/fava-queries' ':!crates/fava-subscriptions'` finds `fava-simple-groups/src/lib.rs:266`, the `fava` test module at `src/lib.rs:372`, `fava/tests/autonomous_relay.rs:78` and the README). Decision 9 replaces it with authorship by the relay's key.

### 8. Derived live values

```rust
impl<T: Send + Sync + 'static> Live<T> {
    pub fn fixed(value: T) -> Live<T>;
    pub fn map<U: Send + Sync + 'static>(&self, f: impl Fn(&T) -> U + Send + Sync + 'static) -> Live<U>;
    pub fn zip<U: Send + Sync + 'static>(&self, other: &Live<U>) -> Live<(Arc<T>, Arc<U>)>;
}
impl<T: Send + Sync + 'static> Live<Vec<Live<T>>> {
    pub fn all(&self) -> Live<Vec<Arc<T>>>;
}
```

- **Sources and derivations:** `Live<T>` becomes either a source, today's shared state plus wake, or a derivation that holds its inputs, its function and a memo.
- **Computing on read:** `snapshot()` on a derivation reads its inputs' snapshots and revisions. If they differ from the memo, it runs the function and bumps its own revision.
- **Changes:** `changes()` waits on any input's `Changes`. For `all`, it also re-arms on the current inner values whenever the outer value changes.
- **No mixed inputs:** after computing, a read checks that every source revision it used is still current. If one moved during the read, it computes again. The value returned therefore matches all sources at a single instant, and two derived values sharing a source can't disagree inside one read.
- **Releasing:** a derivation holds its inputs, and through them any subscription, until it is dropped.

*Alternative rejected:* a task per derived value that pushes new values. Values arrive in whatever order the tasks run, so a value combining two inputs from one source can see one updated and not the other.

### 9. Protocol crates and routers

- **fava-follows:** `follow_lists(fava, authors)` is `fava.subscribe(LiveFilter::from(Filter::new().kind(Kind::ContactList)).authors(authors))`. `follows(fava, authors) -> Live<BTreeSet<PublicKey>>` is that subscription's `flat_map` of each current list's readable `p` keys, so a key stays while any list names it. `follow`/`unfollow` take the current list as a `Match`, signed or not.
- **fava-simple-groups:**
  - `saved_by(fava, authors) -> Live<BTreeSet<SimpleGroup>>`.
  - `events_in(fava, groups, filter) -> Subscription`: live `#h` from the group ids, plus `from` the hosts.
  - `state_of(fava, groups) -> Live<Vec<SimpleGroupState>>`:
    1. Each host's `fava.relays().relay(host).nip11()`, collected with `all`, gives the host keys.
    2. One subscription covers kinds 39000–39005, with live `#d` from the group ids and `only_from` the hosts. It has no author constraint: the host is asked even before its key is known, so its connection exists and a new connection fetches its document again.
    3. A derived value keeps, for each (id, host), only the events with `d = id` authored by that host's current key, and folds them into its state.
- **Routers:**
  - Outbox replaces its cache query with `fava.events().watch([kind 10002])`, applying `Added` and `Removed` to its LRU instead of rebuilding an index per revision. It replaces its indexer query with `relay.req` on each indexer, held by the route's work.
  - Relay hints replaces its query with a watch on the referenced ids. It learns where an event was seen when the event first becomes visible; a later sighting of the same event on another relay is not reported by the watch.
- **Accounts:** the current account as a live set is `accounts.live().map(|a| a.current().into_iter().collect())`.

### 10. `fava`

- **Added:** `fava.relays() -> &RelayPool`, plus `fava.subscribe(impl Into<Request>)`. `fava.events()` stays.
- **Removed:** `relay_read`, `relay_send`, `relay_document` and `subscriptions()`.
- **Construction:** builds the pool from the transport, events, accounts and authentication policy it already receives.
- **Publications** sends with `pool.relay(url).send(event)` and records `Accepted` or `Refused`; it no longer produces `Stopped`. The delivery messages and the removal of `Stopped` belong to `simplify-states`.

## Risks / Trade-offs

- [The merge sets `since` to the merge moment, so an event created earlier that reaches the relay after the merge is not pushed to us.] → Merge only after every merged REQ has sent EOSE, when the stored part has been received. Events stamped in the past that arrive late are already missed by any open REQ with `since`.
- [A read retries while a source keeps changing during it.] → Sources change at human or network pace. A read takes microseconds against the cache, so retries are rare; a test covers a change during a read.
- [One task per subscription.] → The task sleeps on `Changes` and does work only when something changed, as the executor does today.
- [`only_from` no longer filters cached events by the relay they came from.] → Examples that check "what relay R sent" use `relay.req`. Simple-groups state checks authorship by the host key instead.
- [Two matchers, the store's `Filter::match_event` and the unsigned matcher.] → A test runs both over the same events (as signed and as unsigned) and checks that they agree.
- [Relays without NIP-45 may never answer COUNT.] → Count gives `Err("no answer")` after the reply timeout.
- [Removing `Query` rewrites eight examples and two protocol crates.] → Build the new API beside the old one, migrate callers, and delete the old code last; the workspace stays green at every step.

## Migration Plan

1. `fava-live` derived values.
2. `fava-events` watches.
3. Build `fava-relay` and `fava-relay-pools` beside `fava-relays`. `fava-relays` re-exports the shared frames, transport and AUTH vocabulary from `fava-relay`. Moving its code first and then rewriting its API would rewrite the same code twice.
4. The relay handle and its verbs.
5. The new subscriptions next to the old ones.
6. Publications: `created_at` at publish, `unsigned()`, sends through the pool.
7. Routers.
8. Follows and simple-groups.
9. `fava` and examples.
10. Delete `fava-queries`, the old subscription executor and `Relays`.
11. Docs.
12. Verification.

Rollback is reverting the change.
