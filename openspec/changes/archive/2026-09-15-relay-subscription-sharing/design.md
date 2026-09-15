## Context

See `proposal.md` for why. What the approach depends on, at `ef6e1f5`:

- **One lock per relay.** `Shared` holds a `Mutex<State>` with `wires`, `readers`, `sends`, `counts` and `conns` (`crates/fava-relay/src/relay.rs:167-201`).
  - A `Wire` is one REQ id (`fava-N`, `:234-236`) with `filters`, `asked`, `readers`, `eosed`, `awaiting_auth` and a pipeline sender (`:127-137`).
  - A `Reader` is one `Req`, with `filters`, `wires`, `items`, `eose_sent`, `seen`, `replaying` and `held` (`:139-150`).
- **Pipeline.** `on_frame` routes EVENT and EOSE into the wire's pipeline (`:1288-1290`, `:1342-1351`). `open_merged_wire` spawns `run_pipeline` with the wire's filters fixed at that moment (`:577-579`). `run_pipeline` drops events that do not match them (`:884-886`), awaits `context.accept`, then calls `deliver`, `eose` or `close_wire` (`:875-900`).
- **Connection actor.** `run_conn` counts `sessions` and calls `ready(conn, sessions)`, which stores `attempt` (`:927-947`). `run_session` selects on stop, wake, AUTH, reply deadlines and incoming frames (`:1633-1648`).
  - `ready` writes every wire again (`:951-957`), and `resume_waiting` does the same after AUTH (`:1493-1499`).
  - `ConnState::queue` drops frames while not ready (`:104-109`).
  - `disconnect` clears each reader's `seen` (`:1005`).
- **Signatures.** `fava-relay` checks no received event's signature: `Events::accept` does, and `run_pipeline` only reads its `EventAcceptance` (`context.rs:41-48`). The only `verify_signature` in the crate checks the AUTH event fava signed (`context.rs:383`).
- **Callers that read `ReqItem::Event`** (`git grep -n "ReqItem::Event" ef6e1f5 -- crates examples docs`):
  - fava-subscriptions drops them (`crates/fava-subscriptions/src/lib.rs:985`). Outbox holds indexer `Req`s it never reads (`crates/fava-router-outbox/src/lib.rs:96`, `:113-114`).
  - Five e2e apps collect them:
    - `examples/e2e/publish-as-account/main.rs:166`
    - `examples/e2e/reactive-feed/main.rs:233`
    - `examples/e2e/relay-auth/src/main.rs:201`, which also checks exact REQ frames (`:234`, `:374`, `:399`)
    - `examples/e2e/relay-query-routing-explorer/src/main.rs:288`
    - `examples/e2e/simple-groups/main.rs:249`
  - Tests: `crates/fava-relay/src/tests.rs`, `crates/fava/tests/autonomous_relay.rs:115`, `crates/fava/tests/shutdown_release.rs:239`.
  - Docs: `docs/architecture/relays.md:34`, `docs/architecture/API.md:215`, `crates/fava-relay/README.md:15`.
- **`Relay::search`** (`relay.rs:336-338`) is called by `tests.rs:458`, `crates/fava-relay/README.md:21`, `docs/architecture/relays.md:84` and declared in `docs/architecture/API.md:208`.
- **Inherited.** `event-cache-stores` is archived before this lands. `save-before-delivery` lands after it: it changes only how `context.rs` accepts events (`Delivery`, no clock parameter) and never touches `seen_on` or `relay.rs`. At `ef6e1f5`, `run_pipeline` awaits `context.accept` per event (`relay.rs:887-893`). The event arm this change leaves sits on that path.

## Goals / Non-Goals

**Goals:**
- Pablo's three REQ rules in `fava-relay` alone.
- The two known defects fixed: post-EOSE merge and stale replies.
- A REQ yields no events: each event is offered to the event cache once per relay subscription, with no work per REQ.
- One way to make a REQ: `Relay::search` goes.

**Non-Goals:**
- Honouring relay subscription caps (`relay-subscription-limit`).
- Batch acceptance and the acceptor trait (`event-ingest-matching`).
- Covering filters through a broader constraint, a wider time range, or more than one set field.
- Changing `count`, `send`, AUTH policy or NIP-11.

## Decisions

### 1. Names

- **Relay subscription.** Specs and docs say "relay subscription": one REQ fava writes under one id. The bare word is taken by `fava_subscriptions::Subscription`, the app-level object.
  - The private `Wire` becomes `Subscription`, which this design uses as short for relay subscription. Private to `relay.rs`, it collides with nothing there.
  - The private `enum Subscription { Wire, Count }` used to parse ids (`:242-257`) becomes `enum Id { Subscription(u64), Count(u64) }`.
  - Rejected: keeping `Wire`. It names the transport, while the rules are about the relay-side subscription.
- **Reader.** A reader is one `Req`.
- **Reference.** A reader's reference is a subscription id in the reader's `holds` set, plus the reader's id in that subscription's `readers` set.
- **Public names.** `Req`, `ReqItem` and `Relay::req` keep their names. `ReqItem` loses `Event`.

### 2. Covered, and the difference

This is Pablo's case, and nothing wider: *"relay1 already has ids a,b subscribed and a new subscription comes for ids b,c ... b,c - a,b = [c]"*. The difference is taken in exactly one set field (`ids`, `authors`, `kinds`, or one single-letter tag), and every other field must be equal.

`covers(F, N) -> Cover::{All, Values(field, BTreeSet), Nothing}`, for an open filter F and a new filter N:
- `F == N` → `All`. Equal filters join, including with `limit` or `search`.
- F or N has `limit` or `search` → `Nothing`.
  - `limit` caps each filter's stored answer by recency, so `{a,b} limit 20` holds fewer of `b`'s events than `{b} limit 20`.
  - `search` results are ranked by the relay.
- F and N equal in every field except the values of exactly one set field K, where both list values → `Values(K, F.K ∩ N.K)`, or `Nothing` if the intersection is empty.
  - Every other set field, `since` and `until` must be equal.
  - If `F.K ⊇ N.K`, the shared values are all of `N.K`, so N is entirely covered.
- Otherwise → `Nothing`.

`add_reader` runs this for each reader filter N against every filter of every open subscription, pending or sent, in id order (oldest first), each time on what is left of N:
- `All` ends the loop for N;
- `Values` removes the shared values from `N.K` and records the reference;
- an empty `N.K` ends the loop.

The reader references every subscription that returned `All` or `Values`. What is left goes on to decision 3. Only `N.K` shrinks, so every later comparison is still against a filter equal to N outside K.

- **Exact, not minimal.** What is left, together with the references, covers exactly N. Oldest-first can take a subscription whose values a later one also covers. That redundant reference lasts the reader's whole life, keeping the subscription open until the reader goes.
- **Sent whole.** Different kinds and different authors: sent `{kinds:[1], authors:[a]}` against new `{kinds:[1,7], authors:[a,b]}` differs in two set fields, so N is sent whole. A missing constraint (sent `{kinds:[1]}` against new `{kinds:[1], authors:[a]}`) and a different `since` or `until` are also sent whole.
- **Why not containment on the other fields.** It goes beyond Pablo's rule. It can also under-fetch: a relay that caps an unlimited filter's stored answer (NIP-11 `limitation.max_limit`) returns fewer of Alice's notes to a sent `{kinds:[1]}` than to `{kinds:[1], authors:[alice]}`.
- **Waiting for AUTH.** A subscription waiting for AUTH covers like any other. After AUTH it is re-sent, and if AUTH fails its readers get the same `auth-required:` CLOSED their own REQ would get on that connection.
- **Cost.** The pass costs (open subscriptions × their filters × the new REQ's filters) comparisons, under the relay lock, once per new REQ. Each comparison is a field-by-field filter check. Task 5.1 records it at 10, 100 and 1,000 open subscriptions, with no threshold.
- **Rejected: `growable` and `added`** (`:500-555`). They compare against one wire only, and need a strict superset.

### 3. Pending subscriptions and the debounce

- **Constant.** `const REQ_DEBOUNCE: Duration = Duration::from_millis(5)`.
  - Pablo asked for "a few milliseconds".
  - The subscriptions one UI change opens are made in one synchronous pass: fava-subscriptions opens every wanted REQ in one loop (`crates/fava-subscriptions/src/lib.rs:906-935`), and a screen's rows subscribe in one render. Those calls are microseconds apart, well inside 5 ms.
  - 5 ms is under a third of a 60 Hz frame and above tokio's 1 ms timer resolution.
  - Rejected: 10 ms (NDK's window, per pad `fava2/loose-ends`, `notes-client-capabilities.md:743`) and 20 ms (the illustrative window in `docs/architecture/issues/relay-request-sharing.md`). Both add latency with no measured gain.
- **One deadline per relay.** `State` gains `flush_at: Option<Instant>`. A reader that creates a pending subscription while `flush_at` is `None` sets it to now + `REQ_DEBOUNCE`, and later readers never move it.
  - `run_session` adds a select branch on `flush_at`, like the reply deadline (`:1632`, `:1641`). When it fires on a ready connection, `flush` writes every pending subscription and clears `flush_at`.
  - `ready` writes the sent subscriptions, then flushes the pending ones at once if `flush_at` has passed. If it has not, the session's branch flushes them when it fires.
  - So pending subscriptions are written once the connection is ready and the deadline has passed.
- **The pipeline starts at flush.** A pending subscription has no pipeline. `flush` spawns each subscription's `run_pipeline` with its final filters, including every value it absorbed, before queuing its REQ frame. No frame can arrive for an id that has not been written, so nothing is lost. This fixes a trap in today's shape: filters taken when the pipeline is spawned (`:579`) would drop events for absorbed values (`:884-886`).
- **Absorbing (option A, pending Pablo's decision).** What is left of N first tries each pending subscription's filters. A pending filter P takes N when they are equal in every field except the values of one set field, and P then holds the union of those values. Equal filters, including with `limit` or `search`, join.
  - If nothing takes it, a new pending subscription is made. All of one reader's leftover filters go into that single new subscription, so one reader never costs more REQ frames than its own filter count.
  - Option B, putting any pending filters into one REQ, is under Risks, to be revisited in `relay-subscription-limit`.

### 4. References, EOSE, CLOSED, CLOSE

- **Release.** `remove_reader` removes the reader's id from each held subscription:
  - a pending subscription left with no readers is removed and never written;
  - a sent subscription left with no readers is removed and `CLOSE` is queued.
- **EOSE.** A reader yields EOSE when it has not yet sent one on this connection and every subscription it holds has `eose` set. A subscription answered before the reader joined already has `eose`, so `add_reader` sends EOSE under the lock at once.
  - `disconnect` resets `eose` and `eose_sent` as today, so each connection gets its own EOSE.
- **CLOSED.** `close_subscription(id, message)` removes the subscription. Every reader holding it gets `Closed(message)` and is removed, and that reader's other references are released, which may CLOSE them. This is today's `close_wire` (`:794-811`) over references.
  - An `auth-required:` CLOSED that fava can still answer is held in `awaiting_auth` as today (`:1364-1366`).

### 5. `seen_on` is deleted

The private `Cache` trait (`crates/fava-relay/src/context.rs:34-38`) loses `seen_on`, and so do `Events`' impl and `ContextInner::seen_on` (`:318-323`). Its only caller was `Relay::req` (`git grep -n seen_on ef6e1f5 -- crates examples` → `context.rs:37,63,318,321`, `relay.rs:324`). `finish_replay`, `Reader::replaying` and `Reader::held` go with it. After this change `Cache` carries only `accept`, which `event-ingest-matching` replaces with its batch `EventAcceptor`. A joiner needs no replay: the events its relay subscriptions received are already in the event cache.

### 6. A REQ yields no events

```rust
pub enum ReqItem { Eose, Closed(String) }
```

- **Pipeline.** `run_pipeline`'s event arm checks the subscription's filters, awaits `context.accept`, and does nothing else. It reads no readers, so per event the relay does one filter check and one accept for that subscription, however many REQs hold it.
- **Deleted.** `ReqItem::Event`, `Shared::deliver`, `Reader::seen` and its clearing in `disconnect` (`:1005`). A reader's channel carries only `Eose` and `Closed`.
- **`Relay::search` is deleted.** A REQ with search text on its filters is the same REQ.
- **Callers.** fava-subscriptions' `ReqItem::Event(_) => {}` arm goes. Outbox is unchanged. The five e2e apps read what the relay sent through `fava.subscribe`, as apps do. `autonomous_relay.rs` and `shutdown_release.rs` stop matching `ReqItem::Event`. Relay tests assert the event cache (`h.events`) or the test acceptor instead of yielded events.

### 7. Stale replies

- **Tagging.** The pipeline channel carries `(attempt, PipelineItem)`. `to_pipeline` and the non-AUTH branch of `on_closed` stamp the main connection's current `attempt`.
- **Checking.** `run_pipeline`'s EOSE arm calls `Shared::eose(subscription, attempt)` and its CLOSED arm calls `Shared::closed(subscription, attempt, message)`. Each takes the lock, drops the reply unless `conns[Main].ready && conns[Main].attempt == attempt`, and otherwise applies it under that same lock. The check and the apply are one step, so a reconnect cannot land between them. `fail_waiting` has no attempt and calls `close_subscription` directly.
- **How it composes with `event-ingest-matching`'s batch accept.** This change lands first and owns:
  - the `(attempt, PipelineItem)` channel type;
  - the stamping in `to_pipeline` and `on_closed`;
  - `Shared::eose` and `Shared::closed` with their check;
  - the EOSE and CLOSED arms of `run_pipeline`;
  - spawning the pipeline at flush (decision 3).

  This change leaves the event arm per event (`context.accept(..).await`). `event-ingest-matching` replaces only that arm: it drains a batch of queued event items (the batch size is its own), stops before any EOSE or CLOSED, and calls `EventAcceptor::accept(&[Delivery])` once. It does not touch the reply arms or the attempt stamp.
  - Events are never dropped by attempt, so a batch may hold events from two connections.
  - A reply is checked when its arm runs, after the batch before it has been accepted. That is the moment P6's stale window is closed, and batching keeps it.
- **Events are not dropped.** They are real events the relay sent, so they are offered to the cache.
- **Both P6 cases are covered.** Reconnected before the accept finished: `attempt` differs. Accept finished during backoff: `ready` is false.
- **Rejected: clearing the pipeline on disconnect.** That drops events not yet offered, and the pipeline task owns the receiver anyway.

### 8. Reconnect and AUTH

`ready` and `resume_waiting` write each sent subscription's stored `filters` under its id, and nothing else:
- pending subscriptions are flushed only by decision 3;
- no subscription is re-derived from its readers;
- no two are combined.

Spec: "A sent relay subscription is never replaced".

### 9. Relay subscription caps

Without post-EOSE merge, a reader that grows by one value per change holds one more subscription per change. The fifty-additions scenario ends with 51 open subscriptions on one connection. nostr-rs-relay caps at 32 per connection and refuses past that with a NOTICE (pad `fava2/loose-ends`, `notes-client-capabilities.md:1092`). This change does not handle caps.

What `relay-subscription-limit` can build on:
- pending subscriptions are the queue: one that does not fit can stay pending past its deadline and keep absorbing values, without breaking rule 2;
- reference release is the only thing that frees a slot;
- a refusal can go through `close_subscription`, which already ends every reader holding it;
- the decision between options A and B (decision 3) is revisited there.

### 10. Landing order

1. `event-cache-stores`, archived.
2. `relay-subscription-sharing`.
3. `save-before-delivery`.
4. The revised `event-ingest-matching`, which relies on these:
   - a REQ yields only `Eose` and `Closed`, and `Eose` comes after every event before it was offered to the cache;
   - each event is offered once per relay subscription, with no work per REQ holding it;
   - no relay REQ path reads the store;
   - `run_pipeline` carries the attempt, and its batch accept replaces only the event arm (decision 7).
5. `scoped-operations`.

`relay-subscription-limit` follows this change, at its own place in the queue.

The revised `event-ingest-matching` has no `fava-relay` REQ design left. Its only relay seams are the guarantees above, the batch event arm (decision 7) and the `Cache::accept` replacement (decision 5). `direct-resource-composition`'s "Relay-local grouping keeps the original deadline" (`openspec/changes/direct-resource-composition/specs/retained-routing-resources/spec.md`) describes a fixed first-arrival deadline, which decision 3 matches. That change is not edited here.

## Risks / Trade-offs

- **[Open relay subscriptions grow with additions]** → Rule 2 forbids merging, and references free subscriptions only when readers leave. Caps belong to `relay-subscription-limit` (decision 9).
- **[A covering relay subscription outlives the need for some of its values]** → A sent `{a,b}` held only for `a` keeps asking the relay for `b`. Narrowing would replace a sent subscription. The cost is relay traffic for `b` until the last reference goes.
- **[Equal-other-fields coverage sends more REQs than containment would]** → A kind-1 REQ by Alice next to an open kind-1 feed, or one with a different `since`, gets its own REQ. That is Pablo's rule as written, and it avoids under-fetching from relays that cap unlimited filters (decision 2).
- **[A CLOSED on a shared relay subscription ends readers whose own values the relay might accept]** → Their reply says what the relay did to the REQ carrying their values. A new REQ re-asks only what is no longer covered.
- **[Option B, combining any pending filters into one REQ, pending Pablo's call]** → Fewer REQs against relay caps. But one CLOSED would end readers of unrelated filters, one slow filter would hold back EOSE for all of them, NIP-11 `max_filters` would come into play, and no filter could be closed until every reader of the REQ left. Option A is built. Revisit in `relay-subscription-limit`.
- **[The coverage pass holds the relay lock]** → (open subscriptions × filters) comparisons per new REQ. Task 5.1 records it, with no threshold.
- **[`relay-state-without-demand` also MODIFIES "Holding a relay handle is the demand for that relay"]** → A MODIFIED requirement replaces the whole block, so whichever change archives second erases the other's text. This change lands first. `relay-state-without-demand`'s delta must carry this change's version, which names no search, when it is revised or archived.
- **[5 ms more before the first REQ frame]** → Below a frame. The timer fires from the connection actor, so a busy actor adds its own latency, as for reply deadlines today.
- **[Apps, tests and docs read `ReqItem::Event` or call `Relay::search`]** → Task 1.1 moves the fava-relay tests. Task 1.2 moves `crates/fava/tests/autonomous_relay.rs`, `shutdown_release.rs` and the five e2e apps (`publish-as-account`, `reactive-feed`, `relay-auth`, `relay-query-routing-explorer`, `simple-groups`) to `fava.subscribe` and runs them. Task 4.5 runs them again for the new frames, including `relay-auth`, which checks exact frames. Task 6.1 moves `docs/architecture/relays.md` (`:34` and "Search"), `docs/architecture/API.md:208`, `:215` and `crates/fava-relay/README.md`.

## Migration Plan

None: fava2 has no consumers. Rollback is reverting the commit.
