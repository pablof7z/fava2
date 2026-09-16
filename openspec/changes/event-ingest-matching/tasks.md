> Reconciled with `separate-relay-event-ownership`: completed tasks retain historical
> proof of the landed steps. Every remaining measurement, cleanup, and verification
> task runs against non-generic `Events::accept(events, source)` with no `Delivery`,
> relay `Cache`, or `EventAcceptor` compatibility path.

Commands run from the repository root, using `tools/cargow … --locked --offline`. Each new `[[test]]` also gets a Bazel target in `//:all`.

**Store engines (Sep 14 directive).** SQLite is the only engine. This change deletes the old store crates `crates/fava-event-store-memory` and `crates/fava-event-store-redb` **entirely** (group 9) — not just their old-contract root types. Engines return later by implementing `fava_event_store::EventStore` and passing the conformance suite; nothing here may keep a second engine alive for tests.

**Order.** Tasks 1.1–1.3 were built on `ef6e1f5` in `.claude/worktrees/ingest-matching`. Every later task starts only once `save-before-delivery` and `relay-subscription-sharing` are archived: `git grep -n "fn has_event_id" -- crates/fava-event-store/src/lib.rs` finds the trait method, and `openspec list` shows neither change. Otherwise stop and report. `scoped-operations` follows this change.

**Pending.** How watches follow replacement, deletion and expiry is still being decided with the user (design decision 3, "Removals: pending"). No task below implements removals; the tasks for them are added once the decision arrives.

**Line numbers** are at `ef6e1f5`. Where an earlier change rewrote a file, find the named function instead.

**One commit.** Groups 2–5 change the public APIs of `fava-events`, `fava-relay`'s `EventAcceptor`, `fava-subscriptions` and `fava`, and every caller, so they land together. Between their tasks, only the packages each task names build.

**Failing tests on purpose.** Task 1.3 adds two tests that fail; they pass with task 4.1. No verification before 4.1 runs `fava-subscriptions`' tests.

**Network.** Task 2.2 fetches `imbl` 7.0.2 once; every other command runs offline.

**Lock file.** The first command after a `Cargo.toml` change runs without `--locked`; later commands use `--locked`.

## 1. Workload and baseline

- [x] 1.1 Add `crates/fava-events/tests/support/workload.rs` (design decision 9). It reads `tmp/bench/signed-1m.jsonl` (or `FAVA_BENCH_EVENTS`) and derives the nine watch mixes and the W sweep from the file's authors, `e`, `p` and `h` values, and which relays send each event for the multiplexing benchmark (25% of events from 2–5 relays, the rest from one). It has a fallback seeded with `rand::rngs::Xoshiro256PlusPlus` for unit tests. Start it with `#![allow(dead_code)]`. Export it from `crates/fava-events/BUILD.bazel` with `exports_files(["tests/support/workload.rs"])`. Unit tests on the fallback: the same seed gives the same mixes and the same relay assignment, every mix matches at least one event, and over 100,000 events the share sent by 2–5 relays is 25% ± 1%. Verify: `tools/cargow nextest run -p fava-events --locked --offline`.
- [x] 1.2 On today's code, add `crates/fava/tests/multiplexing.rs` (`[[test]] multiplexing`, Bazel `//crates/fava:multiplexing` in `//:all`, with the workload of task 1.1 included by `#[path = "../../fava-events/tests/support/workload.rs"]` and listed in the target's `srcs` as `//crates/fava-events:tests/support/workload.rs`). Add the `#[ignore]` measures `fan_in`, `fan_out` and `observer_latency` of design decision 9, with its assembly, relay fixture, copies and observers, asserting no threshold. `fan_out`'s direct path uses today's `Fava::accept(event, source)`, and its frame path runs the `identical` mix only. Timed measures run on a Tokio runtime with `worker_threads = 4`. Run them in release over `tmp/bench/signed-1m.jsonl` and record under "Before" in `openspec/changes/event-ingest-matching/benchmarks.md`: for `fan_in`, distinct events/s and frames/s per R, with and without copies; for `fan_out`, frame to last `next()` and `accept` return p50/p99 per k and run, the cost per extra holder, and the non-matching accepts' max latency; for `observer_latency`, p50/p99/max per run. Verify: `tools/cargow test -p fava --release --test multiplexing --locked --offline -- --ignored --nocapture fan_in fan_out observer_latency` exits 0; `tools/bazelw build //crates/fava:multiplexing --repository_disable_download` passes; `grep -n -E "^## Before|fan_in|fan_out|observer_latency" openspec/changes/event-ingest-matching/benchmarks.md` shows the section and all three measures.
- [x] 1.3 On today's code, add two red tests to `crates/fava-subscriptions/tests/stream.rs`. Neither calls `next()` before the step that says so.

  `a_relays_eose_is_for_the_request_the_results_show` covers the scenario "Results read right after the request changes" of the `event-subscriptions` requirement "A changed request is routed again". It uses the file's `network` helper, with Alice and Bob routed to relay R, a live authors `Value` starting at Alice, and Bob's note cached. It waits on `live().changes()`, never on a sleep (not the file's polling `wait_for`, `:581-589`):
  - R sends EOSE for the REQ for Alice's notes; wait on the results' changes until R shows EOSE;
  - set the authors to Bob and, with no `.await` in between, read `live().snapshot()`: the events are exactly Bob's note and R shows no EOSE;
  - read the REQ for Bob's notes and send EOSE for it; wait on the results' changes until R shows EOSE; the first `next()` calls then yield Bob's note, then `Item::Eose(R)`.

  `a_reader_started_after_eose_yields_it` covers the scenario "A reader created after a relay answered" of "A subscription streams its results". Alice is routed to R. R sends Alice's note and EOSE; wait on `live().changes()` until R shows EOSE; the first `next()` calls then yield the note, then `Item::Eose(R)`. R then sends a second note of Alice's on the same REQ, and the next `next()` yields that note. A duplicate EOSE would already be queued ahead of it, so this check needs no timer.

  These two are the red tests. The late-reply unit test (stale number, stale token) is written with task 4.1, because it drives private functions that 4.1 creates; end to end it would already pass today, because the biased `select!` runs the next pass before a queued item (`crates/fava-subscriptions/src/lib.rs:972-980`). Verify: `tools/cargow nextest run -p fava-subscriptions --test stream --locked --offline -E 'test(a_relays_eose_is_for_the_request_the_results_show) | test(a_reader_started_after_eose_yields_it)'` fails for both: the first at the read right after the change to Bob (R still shows the EOSE of Alice's REQ), the second at its second `next()`, which times out waiting for `Item::Eose(R)` (today a new reader's queue holds only the current matches, `:583-592`). Record the failure output under "Before" in `openspec/changes/event-ingest-matching/verification.md`. If it passes, stop for review. Task 4.1 makes it pass.

**1.4, handed over.** `a_second_search_gets_what_the_first_received`, built in `crates/fava-relay/src/tests.rs` of `.claude/worktrees/ingest-matching`, covers a joiner's replay, which `relay-subscription-sharing` owns. That change adopts the test; this change neither carries nor deletes it.

- [x] 1.5 Once `save-before-delivery` and `relay-subscription-sharing` are archived, carry tasks 1.1–1.3 from `.claude/worktrees/ingest-matching` onto master. That worktree also holds unrelated uncommitted store work (the `fava-event-store-memory` and `-redb` edits, the deleted `crates/fava-e2e-relay-fixture`) and an old-numbered `tasks.md`; carry none of it. Carry only:
  - `crates/fava-events/tests/support/workload.rs`, with its `rand` dev-dependency and `[[test]] workload` in `crates/fava-events/Cargo.toml`, and its `exports_files` and `rust_test(name = "workload")` in `crates/fava-events/BUILD.bazel`;
  - `crates/fava/tests/multiplexing.rs`, with its `rand` dev-dependency in `crates/fava/Cargo.toml`, its `rust_test(name = "multiplexing")` in `crates/fava/BUILD.bazel`, and `//crates/fava:multiplexing` in the root `BUILD.bazel`'s `//:all`;
  - `a_relays_eose_is_for_the_request_the_results_show` and `a_reader_started_after_eose_yields_it` in `crates/fava-subscriptions/tests/stream.rs`;
  - `benchmarks.md`'s "Before" section, and `verification.md`'s "Before" record for task 1.3. The record for task 1.4's search test is dropped, since `relay-subscription-sharing` owns that test.

  Change only what those changes' APIs need, such as `Fava::accept`'s result type in `multiplexing.rs`, and make the workload feed timed runs only events no rule removes (design decision 3, "Removals: pending"). Then:
  - run 1.3's filtered command; both tests still fail at the same steps; record the output under "Before, on master" in `verification.md`;
  - rerun 1.2's measures in release, with the same sizes as "Before", and record them under "Before, on master" in `benchmarks.md`;
  - add 10,000 `Fava::accept` calls of new notes with no watch open, on the memory store holding 50,000 events, and record under "Before, on master" their return p50 as `a₅₀` and p99 as `s₉₉`. From `a₅₀`, compute and record each burst's bound (design decision 9);
  - if `s₉₉` exceeds 225 µs, stop and report it as a `save-before-delivery` regression, to be fixed in that change. The 10 ms `fan_out` shared threshold is never re-derived;
  - if `a₅₀` exceeds 75 µs, record `MAX_BATCH` = ⌊4.8 ms / `a₅₀`⌋ with its derivation, for task 3.1.

  Verify: `tools/cargow nextest run -p fava-events --locked --offline` passes; `tools/cargow test -p fava --release --test multiplexing --locked --offline -- --ignored --nocapture fan_in fan_out observer_latency` exits 0; 1.3's filtered command fails as recorded; `grep -n "^## Before, on master" openspec/changes/event-ingest-matching/benchmarks.md openspec/changes/event-ingest-matching/verification.md` finds both.

## 2. fava-events

- [x] 2.1 Replace `save-before-delivery`'s `Events::accept(event, source)` with `accept(&[Delivery]) -> Vec<Result<(), AcceptError<S::Error>>>` (design decision 1). Run that change's accept path for the whole batch: ephemeral events as it says; `has_event_id` for each other delivery; verification of those not held; one `save` of the valid deliveries in order; delivery of held new events only; `Ok(())` for every valid delivery. Read no sources. Migrate `save-before-delivery`'s `crates/fava-events/tests/ingest.rs` and `watch.rs` to the batch call, keeping every assertion. Unit tests in `src`, with `verification_attempts` counting signature verifications:
  - "Five relays at once": five batches holding N from five relays, accepted from five threads released by one `Barrier`, with 100 matching watches: each watch drains exactly one `Added(N)`;
  - once a save says N is held, a copy of N is saved with no signature verification;
  - seeded: 10,000 distinct events, 25% in 2–5 copies, accepted in order from one thread: 10,000 signature verifications;
  - "One forged event in a burst": the forged delivery is refused alone;
  - a store failing a batch's save returns `Store` for every delivery in it and delivers nothing;
  - after `shutdown`, every result is `Err(Closed)`.

  Add `crates/fava-events/tests/batch.rs` (`[[test]] batch`, with a Bazel target in `//:all`) for the source side of "Five relays at once": after the five batches, `query` on N's id returns one record whose sources are exactly the five relays. No test in `src` reads sources. Verify: `tools/cargow nextest run -p fava-events --locked --offline` passes, and `git grep -n "sources()" -- crates/fava-events/src` is empty.
- [x] 2.2 Give watches their current map and net queue, for delivered events (design decision 3):
  - `current: imbl::OrdMap<EventId, EventRecord>` replaces `reported`; `Watch::current() -> OrdMap<EventId, EventRecord>`; `Watch::drain() -> Drained { changes, current }`;
  - a delivered event whose id the watch already holds changes nothing;
  - the queue is net per event since the last drain;
  - keeping removals working on `current` is pending (design decision 3, "Removals: pending").

  With network access, add `imbl = "=7.0.2"` as a workspace dependency and fetch it with `tools/cargow fetch` and `tools/bazelw build //crates/fava-events:lib`. Unit tests:
  - an ephemeral event is drained once as `Added` and never appears in `current`;
  - two concurrent accepts of new note N, each saved held, leave a matching watch draining exactly one `Added(N)`;
  - while one thread delivers to 10,000 watches, another thread's `drain` and `current` on one of them return;
  - with a thread accepting notes in a loop, 10,000 drains each return a `current` equal to the previous drain's with the drained changes applied.

  Verify: `tools/cargow nextest run -p fava-events --locked --offline` and `tools/bazelw build //crates/fava-events:lib --repository_disable_download` pass.
- [x] 2.3 Implement the matcher in `crates/fava-events/src/matcher.rs` in place of checking every watch, with entry and check counters (design decision 2). A watch opening or refiltering is filed under both filter sets. Unit tests:
  - each anchor rule;
  - filters equal but for `limit`, `since` or `until` share one entry, and each watch's own bounds still apply;
  - `e` and `p` values are probed as decoded bytes, and other tag values by `&str`, without allocating (a counting allocator in the test);
  - the prebuilt tag check equals `match_event`'s tag check over 10,000 seeded (filter, event) pairs;
  - the matcher counts of decision 9;
  - "k holders": for k ∈ {1, 100, 10,000}, exactly k changes queued, none to 10,000 non-matching profile watches, with 1 check; the same event from a second relay queues none;
  - a filter whose `ids`, `authors` or `kinds` is an empty set is filed as if that field were absent; a filter with an empty tag set is filed nowhere;
  - the differential test against a linear scan: 2,000 seeded filters, including empty sets, under random register, drop and refilter; 5,000 events;
  - a `#[test] #[ignore] fn bench`, which first records the linear scan's numbers as the matcher's "before" numbers in `benchmarks.md`.

  `save-before-delivery`'s gap-free opening test still passes. Verify: `tools/cargow nextest run -p fava-events --locked --offline` passes.
- [x] 2.4 Make `Watch::refilter` query only what changed (design decision 4): a filter that only gains values in one set field is queried for the added values with its `limit`; any other changed or new filter is queried whole; removals are the held events no new filter matches; a refilter that only narrows, and `watch(vec![])`, make no store query. Tests in `crates/fava-events/tests/watch.rs`:
  - growing `authors` with `limit` 20 keeps what was held and adds the new author's newest 20;
  - narrowing removes only events matched solely through removed values, and succeeds over a store wrapper whose `query` fails, because it asks the store nothing;
  - `watch(vec![])` succeeds over that same failing store;
  - over 200 seeded refilters of filters without `limit`, each watch's `current` equals a fresh watch's on the same filters;
  - a refilter whose query fails leaves the old filters and still reports a note matching them;
  - dropping a `Watch` inside a change callback does not deadlock;
  - dropping 10,000 watches leaves the matcher empty.

  Verify: `tools/cargow nextest run -p fava-events --locked --offline` passes.

## 3. The batch acceptor

- [x] 3.1 In `crates/fava-relay`, replace the async per-event `EventAcceptor` and the private `Cache::accept` with `pub trait EventAcceptor { fn accept(&self, deliveries: &[Delivery]) -> Vec<EventAcceptance>; }`, implemented for `Events<S, C>` in `context.rs` by mapping `AcceptError` (design decision 5). `RelayContext` holds it as `Arc<dyn EventAcceptor>`; remove `CacheOwner` (`src/context.rs:75-78`), `RelayContext::with_events` (`:206`) and `with_events_and_authentication` (`:236`), as far as `relay-subscription-sharing` left them. In `run_pipeline`, the one call becomes: take the event received plus the events queued behind it, up to `MAX_BATCH = 64` (or the value task 1.5 recorded), stopping before any reply, and call `accept` once in a blocking task; leave everything else in `run_pipeline` as `relay-subscription-sharing` left it. Migrate `fava-transport-websocket`'s test acceptor and `examples/crates/event-samples`' `fetch-events`. Tests in `src/tests.rs`:
  - with the gated `EventAcceptor` of `relay-subscription-sharing` task 1.1, moved to the batch trait: the relay sends event 1, and the gate holds that first call; the relay then sends events 2–10 and EOSE, and the gate opens. The acceptor saw exactly two calls, `[1]` and `[2..10]`; the REQ yields 1–10 then EOSE; and each event was saved and delivered to a matching watch before it was yielded;
  - the relay sends 5 events, EOSE, then 5 more on the same REQ: no call holds events from both sides of the EOSE, and the REQ yields the first 5, EOSE, then the next 5;
  - "the batch head" of design decision 9: the relay sends 1,000 events; every call holds at most `MAX_BATCH` events, and the REQ yields the first event before the gated acceptor is released for the call holding the 65th.

  Verify: `tools/cargow nextest run -p fava-relay -p fava-transport-websocket -p event-samples --locked --offline` passes, and `git grep -n "BoxFuture<EventAcceptance>" -- crates/fava-relay/src` is empty.

## 4. Subscriptions

- [x] 4.1 In `crates/fava-subscriptions`, apply request changes in one `Core` lock hold and make relay replies follow the applied request (design decision 6):
  - `sync`, under the `Core` lock: `watch.refilter`, then on success number the applied request, reset every relay's reply, and drain; on failure keep the old request and set `Results::error`;
  - each network pass runs `sync`, takes the applied request's filters and number under one lock instead of reading `Request::current()` (`:868`), and recomputes every asked relay's reply from the REQs it keeps (today only touched relays, `:951-966`);
  - `run_network` opens each REQ as a replies-only REQ through `relay-subscription-sharing`'s API (today `req`, `:914`), so its forwarding task carries only EOSE and CLOSED;
  - each `OpenReq` carries a token from a counter private to `run_network`, sent with each forwarded reply, and a reply whose token differs from `open[key]`'s is dropped;
  - `Core::reply(relay, reply, item, number) -> bool` compares the number under the lock that stores the reply; refused replies are kept in arrival order and handled again right after the next pass if their tokens still match, and replies refused a second time wait, in order, for the pass after the next wake;
  - `Item::Eose(R)` is queued each time R's level turns on, including from a pass's recompute, and `Item::Closed` for each accepted CLOSED;
  - a new reader's queue starts with the current matches, then `Item::Eose` for each relay whose EOSE the results show and `Item::Closed` for each CLOSED they show, seeded under the lock that queues replies.

  Tests:
  - a `#[cfg(test)]` unit test in `src/lib.rs` drives the loop's private reply handling and `Core::reply`:
    - an EOSE refused for a stale number is handled again after the next pass, so R shows EOSE and one `Item::Eose(R)` is queued;
    - with authors Bob → Carol → Bob, a reply carrying the first Bob REQ's token is dropped, though `open` holds a REQ with the same key;
    - a `reply` whose own `sync` applies a changed request returns `false` and stores nothing;
    - a pass whose recompute turns on a kept REQ's EOSE under a new number queues one `Item::Eose(R)`;
    - route growth with no request change: a new REQ on an answered relay yields exactly one more `Item::Eose(R)` once it sends EOSE;
    - a reader seeded with R's EOSE gets no second one while R's level stays on;
  - over a gated test store, while a request change's `refilter` query waits on the gate, `live().snapshot()` from another thread waits too, and `accept` of an unrelated note returns;
  - "Cached first, then the network": over a store holding Bob's notes A and B, `subscribe` returns with both in `live().snapshot().events`, R's REQ is written after that, and after R sends C and EOSE, `next()` yields A, B, C, then `Item::Eose(R)`;
  - `a_relays_eose_is_for_the_request_the_results_show` and `a_reader_started_after_eose_yields_it` from task 1.3 pass, with only their assembly migrated and every assertion unchanged.

  Verify: `tools/cargow nextest run -p fava-subscriptions --locked --offline` passes.
- [x] 4.2 Rewrite `Core::sync` and `results()` to apply only what changed (design decision 6): `unsigned` replaces `pending`, `stored` is removed, `shown` and `Results::events` become `imbl::OrdMap`, groups recompute from the `current` map `drain` returns, and `overlay` stays as `#[cfg(test)] fn overlay_reference`. Give each reader a slab queue with an unread index, popped one item at a time under the `Core` lock (today `next()` takes the whole queue, `:722-731`). Unit tests:
  - the incremental-sync differential against `overlay_reference`, which first records its numbers as the subscription "before" numbers in `benchmarks.md`;
  - the subscription timing thresholds of decision 9;
  - a read with nothing changed skips `Request::current()`;
  - ties in group display: versions A and B of one coordinate with the same `created_at`, A's id lower, reaching the subscription A then B, B then A, one cached and one live, and one of them unsigned: the group shows exactly A, and for signed A and B `Match::wins_over` agrees with nostr's `impl Ord for Event`;
  - `results()` twice shares one map (`OrdMap::ptr_eq`);
  - `sync` takes the changes and the `current` map from one `drain` and recomputes groups from that map only;
  - "Readers": a later `Item::Event` for an id replaces its unread `Item::Event` or `Item::Removed` in place; `Item::Removed` replaces an unread `Item::Event` in place, or drops it when the id was not in the reader's view, seeded items counting as unread; `Item::Eose` and `Item::Closed` are never dropped and keep their order; the scenario "A seeded match removed before it is read", pending (design decision 3); "Signing fails" still yields two items;
  - "Queue storage": push, pop, replace and drop are O(1) through the unread index; freed entries are reused; over 1,000 seeded steps with a reader popping at random points, the popped items applied to its view give the current results, and unread items never exceed the "Readers" bound; with 1,000 readers stalled together over 5,000 items of churn, no `sync` or `reply` rebuilds a slab; after a stalled reader with 100,000 items reads them all, its capacity is at most 4 × its entries; a reader's `next()` called 1,000 times builds no derived `Live` after the first; a `flat_map` value read after 1,000 changes leaves an empty index;
  - in `tests/stream.rs`, "a stalled reader" of decision 9, covering "One stalled subscription" and "A reader falls behind": pending (design decision 3, "Removals: pending").

  Verify: `tools/cargow nextest run -p fava-subscriptions --locked --offline` passes.
- [x] 4.3 Share identical subscriptions (design decision 6):
  - in `crates/fava-live`, add `Live::ptr_eq(&self, other: &Live<T>) -> bool`, documented "true when both are the same view; false says nothing about the values", with unit tests: views of one `Value` and their clones are `ptr_eq`; two `Value`s holding equal values are not; two `map` calls over one source are not; a clone of one derived view is. Add to `Live::derived`'s doc that `Live::derived([], f)` is closed from the start, so matching it by value relies on `compute` reading only its inputs (`crates/fava-live/src/derived.rs:157-161`), and update the `fava-live` README's surface list;
  - in `crates/fava-subscriptions`, add the private `RequestKey` and `holders: HashMap<RequestKey, Vec<Weak<Holder>>>`. `subscribe` shares a live `Holder` whose live inputs match (closed by value, open by `Live::ptr_eq`); on a miss it opens the watch and builds the `Core` outside the `holders` lock, then shares a `Holder` inserted meanwhile or inserts its own, and starts the network task only after inserting. `Holder::drop` removes its own `Weak` and an emptied bucket.

  Tests:
  - "k identical subscriptions" of decision 9, from `#[cfg(test)]` counters in `src/lib.rs`;
  - "Equal values from different live inputs": two subscriptions over two different `Value`s holding equal sets open 2 watches, and changing one `Value` changes only its subscription's results;
  - subscriptions that differ only in the `only_from` relays' `Value`, in event references, or in the unsigned input do not share; clones of one `Value` do; two over `Live::fixed` with equal sets do;
  - a subscription sharing a `Core` returns with the current matches in `live().snapshot().events`;
  - a reader of a sharing subscription created after another reader has read everything is seeded with the current matches and replies, and the first reader's items are unchanged;
  - dropping all but one sharing subscription keeps the REQs open; dropping the last ends the network task, and a later identical `subscribe` builds a new `Core`;
  - two identical `subscribe` calls started together from two threads, released by one `Barrier`, share one `Core`, and the losing `Core` opens no REQ (a `#[cfg(test)]` count of REQs opened by `run_network`; REQ frames cannot show it, because `relay-subscription-sharing` reuses sent subscriptions); dropping the losing `Holder` removes nothing from `holders`;
  - subscribing and dropping 10,000 distinct requests leaves `holders` empty (a `#[cfg(test)]` accessor).

  Verify: `tools/cargow nextest run -p fava-live -p fava-subscriptions --locked --offline` passes.

## 5. Facade, routers and examples

- [x] 5.1 In `crates/fava` and `crates/fava-publications` (design decision 7):
  - `Fava::accept(event) -> Result<(), AcceptError<S::Error>>`, recording `Source::Local`;
  - `Fava::watch(filters)`, `Fava::query(filters, sources)` and `Fava::count(filters, sources)`, each calling the `Events` method of the same name;
  - remove `Fava::events()` (`crates/fava/src/lib.rs:175`), and migrate the unit test at `src/lib.rs:704` to the `Events` its assembly holds;
  - the assembly gives `RelayContext` the `Events` as `Arc<dyn EventAcceptor>`;
  - Publications' `accept_one` calls `events.accept` with one `Source::Local` delivery, and its test acceptors implement the batch trait.

  Tests in `crates/fava/src/lib.rs`:
  - `fava.accept` of a valid note: `fava.query` on its id returns one record whose `sources()` is exactly `{Source::Local}`;
  - an invalid signature returns `Err(AcceptError::BadSignature)`, and after `shutdown`, `Err(AcceptError::Closed)`;
  - `fava.count` on an unlimited filter equals the length of `fava.query` on it;
  - `fava.watch` over a store holding a matching note returns a watch whose `current()` holds it.

  Verify: `tools/cargow nextest run -p fava --lib -p fava-publications -p fava-publications-redb --locked --offline` passes, and `git grep -n "pub fn events(" -- crates/fava/src` is empty.
- [x] 5.2 In the routers (design decision 7):
  - Outbox calls `fava.watch(..)` in `new` (today `crates/fava-router-outbox/src/lib.rs:40-43`), and opens its indexer lookups (`:96`) as replies-only REQs through `relay-subscription-sharing`'s API; `README.md:16` names `fava.watch(..)`;
  - RelayHints opens one watch with `fava.watch(vec![])` in `new`, keeps a count per referenced id, refilters once when an opened route adds a new id and once when a dropped route's work brings a count to zero, with `vec![]` when no ids remain, refilters while holding the counts mutex, and reads sources in `routes()` from `Watch::current()`; its README says it keeps one watch over the ids its open routes reference;
  - `crates/fava-router-hints/tests/routed_reads.rs:50` builds its `Subscriptions` from the `Events` its assembly holds.

  Tests:
  - RelayHints, a `#[cfg(test)]` unit test in `src/lib.rs` with a counter of refilters: a route referencing two ids no open route references makes exactly one refilter; a second route referencing the same ids makes none; closing the first makes none; closing the second makes one, with `vec![]`, and a note accepted afterwards leaves the watch's next drain empty;
  - RelayHints over the SQLite store (created at a temp path), with event E stored with sources `{R}`: a route referencing E's id returns R from its first `routes()`;
  - RelayHints over a store failing its next query: a route's refilter fails, and the next route opened refilters to every referenced id, after which both routes return their events' relays.

  Verify: `tools/cargow nextest run -p fava-router-outbox -p fava-router-hints --locked --offline` passes, and `git grep -n "\.events()" -- crates/fava-router-outbox crates/fava-router-hints` is empty.
- [x] 5.3 Migrate every remaining caller in `crates/` and `examples/`, as the earlier changes left them:
  - `fava.accept(event, source)` → `fava.accept(event)`; `Events::accept(event, source)` → `events.accept(&[Delivery { .. }])`;
  - `fava.events().query(..)`, `.count(..)` and `.watch(..)` → `fava.query(..)`, `fava.count(..)` and `fava.watch(..)`, including `crates/fava/tests/shutdown_release.rs`;
  - `Results::events` uses that need a `BTreeMap`;
  - `examples/e2e/events-lifecycle`: remove every relay source passed to `fava.accept` (today `src/main.rs:102`, `:112`, `:130`, `:145`, `:166`). Add `#[tokio::test] two_relays_multiplex_to_four_subscriptions` on the `ChannelTransport` its test uses:
    - relays R and S; Dave's notes N and M;
    - subscriptions A and B, each built separately as `Request::new([Filter::new().kind(Kind::TextNote).author(dave)]).only_from(Live::fixed({R, S}))`; C on `kind 1` and D on `authors [dave]`, each `only_from(Live::fixed({R, S}))`;
    - R and S each answer every REQ with N, then EOSE;
    - B's reader yields `Item::Event(N)`, then stops reading for the rest of the test;
    - once N shows in A's results, A's and B's `live().snapshot().events` are `OrdMap::ptr_eq`;
    - after both relays' EOSE, R sends M on its REQs;
    - each of A, C and D yields exactly `Item::Event(N)`, then `Item::Eose(R)` and `Item::Eose(S)` in either order, then `Item::Event(M)`;
    - `fava.query` on N's id returns one record whose `sources()` is exactly `{Source::Relay(R), Source::Relay(S)}`;
  - update `examples/e2e/events-lifecycle/README.md` (no relay URLs as forged sources; the multiplexing test) and `examples/e2e/README.md:11`, which claims "source occurrence";
  - `examples/e2e/relay-query-routing-explorer`: delete `wait_for_ids` (`src/main.rs:304-335`); its calls (`:453`, `:472`, `:481`) become `wait_for` over `subscription.live()`, done when `relays[relay].eose` holds and the ids equal the expected set, with `failure` still failing on a CLOSED message or an error; `QUERY-MILESTONE.md:13` names the EOSE level in place of `Item::Eose`.

  Verify: `git grep -n -E "\.events\(\)" -- crates examples` is empty; `git grep -n -E "(fava|events)\.accept\(.*,[[:space:]]*(None|Some\()" -- crates examples` is empty (the old second argument, never a comma inside a nested call); `git grep -n "fn wait_for_ids" -- examples` is empty; `git grep -n "Item::" -- examples/e2e/relay-query-routing-explorer/QUERY-MILESTONE.md` is empty; `git grep -n "source occurrence" -- examples/e2e/README.md` is empty; `tools/cargow nextest run --workspace --all-targets --locked --offline` passes; `tools/bazelw test //examples/e2e/events-lifecycle:test //examples/e2e/relay-query-routing-explorer:test //examples/e2e/relay-query-routing-explorer:e2e --nocache_test_results --runs_per_test=5 --repository_disable_download` passes.
- [x] 5.4 Add `one_event_from_five_relays` to `crates/fava/tests/multiplexing.rs`, not ignored: the end-to-end part of "one event from five relays" in design decision 9. Five relays on `ChannelTransport` send note N, then EOSE, to 100 subscriptions; each subscription's `next()` yields N once and each relay's `Item::Eose`; then one relay sends a second note M, and each subscription's next item is M. Verify: `tools/cargow nextest run -p fava --test multiplexing --locked --offline`, 20 times with `--retries 0`.

## 6. Measurements

- [ ] 6.1 Multiplexing first. In `crates/fava/tests/multiplexing.rs`:
  - add the `#[ignore]` measures `slow_observer` and `memory` (with the counting global allocator) of design decision 9, without `memory`'s add-and-delete run, which waits for the pending removal decision;
  - give `fan_in` its R = 1 runs on 1, 2 and 4 Tokio worker and blocking threads (recorded, no threshold), and record frames per distinct event;
  - give `fan_out` its shared run (`identical`, `Live::fixed` built per call), its shared-handle run (one open `Value`'s `Live` cloned to all k) and its unshared run (`live kinds`), all through `Fava::accept` and each also with results clones held, plus the shared run as one relay frame, recorded only;
  - give `observer_latency` its bursts of D = 500 and D = 5,000, each bounded by 10 ms + D·(`a₅₀` + 50 µs) + P·1 µs with task 1.5's `a₅₀` and the burst's expected delivered pairs P from the workload's linear match, and its batch-head run (100 times, 1,000 events in one burst with only the first matching);
  - give `memory` its stalled-together run;
  - assert every threshold in decision 9's table: `fan_in`; `fan_out` shared ≤ 10 ms and unshared ≤ 136 ms, on the `Fava::accept` path, and its slope in both runs; `observer_latency` single events ≤ 10 ms, batch head ≤ 10 ms, and bursts ≤ 10 ms + D·(`a₅₀` + 50 µs) + P·1 µs with task 1.5's fixed `a₅₀`; `slow_observer`; `memory`.

  Then add `crates/fava-events/tests/ingest_bench.rs` (the time per batch of `MAX_BATCH` in bursts of 500 and 5,000 at W = 10,000 over the SQLite store) and `crates/fava-subscriptions/tests/sync_bench.rs` (`#[ignore]`, `[[test]]`, Bazel targets), with the secondary thresholds. Run all of them in release over `tmp/bench/signed-1m.jsonl` and `tmp/bench/real.jsonl`, and record in `benchmarks.md`, multiplexing first: "After" beside "Before" and "Before, on master" for `fan_in`, `fan_out` and `observer_latency`; then `slow_observer` runs (a), (b), (c); then `memory`; then the secondary tables. `benchmarks.md` records the machine's core count. Stop for review if a threshold fails. Verify, each passing:
  - `tools/cargow test -p fava --release --test multiplexing --locked --offline -- --ignored --nocapture`;
  - `tools/cargow test -p fava-events --release --lib matcher::tests::bench --locked --offline -- --ignored --nocapture`;
  - `tools/cargow test -p fava-events --release --test ingest_bench --locked --offline -- --ignored --nocapture`;
  - `tools/cargow test -p fava-subscriptions --release --test sync_bench --locked --offline -- --ignored --nocapture`;
  - `tools/bazelw build //crates/fava:multiplexing //crates/fava-events:ingest_bench //crates/fava-subscriptions:sync_bench --repository_disable_download`;
  - `grep -n -E "^## After|fan_in|fan_out|observer_latency|slow_observer|memory" openspec/changes/event-ingest-matching/benchmarks.md` shows the section and all five measures.

## 7. Docs

- [x] 7.1 Update the docs, as the earlier changes left them:
  - `docs/architecture/events.md`: batch accept on `save-before-delivery`'s accept path; the matcher; a watch's current map and net queue; refilter queries; delivery waits on no observer; `fava.accept(event)`, `fava.watch`, `fava.query` and `fava.count` wherever it names `fava.events()`;
  - `subscriptions.md`: `imbl::OrdMap` results; a request change applied in one `Core` lock hold; relay replies following the applied request; reader seeding and one unread item per event; shared `Core`s; live sets only adding;
  - `relays.md`: the batch `EventAcceptor` and `MAX_BATCH` only;
  - `routing.md`, wherever it names `fava.events()`: Outbox watches with `fava.watch`; RelayHints keeps one watch and refilters it;
  - `API.md`: the table of design decision 8;
  - `docs/testing.md`: a "performance" section, not part of the gates, with the `event-samples` commands and the benchmark commands, the multiplexing benchmark first.

  Verify: `grep -n "fava\.events()" docs/architecture/*.md` is empty, and `tools/cargow test --workspace --doc --locked --offline` passes.

## 8. Gates

- [ ] 8.1 On one unchanged tree, run the gates in `docs/testing.md` (workspace nextest, doctests, fmt, clippy `-D warnings`, `tools/check-build-parity.sh`, `tools/bazelw test //:all --nocache_test_results --repository_disable_download`) and `openspec validate event-ingest-matching --strict`. Record each command, its result and the tree fingerprint in `openspec/changes/event-ingest-matching/verification.md`. Verify: every gate passes and `verification.md` lists them.

## 9. Store cleanup: repair the callers of the deleted store crates

The crates are already deleted (owner directive; `event-cache-stores` commit 9d22a3f) — nothing here deletes anything. Runs with task 5.3's caller migration and before task 8.1's final gates. With `Events` generic over the new `fava_event_store::EventStore`, every remaining reference to `MemoryEventStore` / `RedbEventStore` (27 test/example files: the test targets of 12 crates, all 8 e2e examples, `fava`'s cfg(test) assembly) becomes `Events<SqliteEventStore>` over a store `create`d at a unique temp path (a `ManualClock` where a test needs one). Spikes referencing the deleted crates by path in their self-contained locks are fixed or archived here too.

- [ ] 9.1 Repair every caller of the deleted crates (the deletion itself is already landed; keep `redb` the library — `fava-publications-redb` uses it):
  - switch each of the 27 still-referencing test/example files to the SQLite store at a temp path (fava, fava-events, fava-relay, fava-relay-pools, fava-accounts, fava-follows, fava-publications, fava-publications-redb, fava-router-outbox, fava-router-hints, fava-subscriptions, fava-simple-groups test targets; the 8 `examples/e2e` entry points; `fava`'s cfg(test) assembly);
  - `spikes/api-performance` and `spikes/app-construction` reference the crates by path in their self-contained locks — fix their manifests or archive the spikes;
  - re-create what redb's unported tests proved against the SQLite store — durability/crash (covered by `fava-event-store`'s conformance crash case), restart across process death (a `create`/`open` test in `crates/fava/tests/routing.rs` in place of the redb one at `:153-192`), and file-lock release / `Indeterminate` recovery (rewrite `crates/fava/tests/shutdown_release.rs:133-408` against SQLite's `open` refusal and writer-connection error surface).

  Verify: `git grep -n "fava-event-store-memory\|fava-event-store-redb" -- Cargo.toml Cargo.lock BUILD.bazel MODULE.bazel tools .symbol-gate crates examples` is empty; `tools/cargow build --workspace --offline`; `tools/cargow nextest run --workspace --all-targets --locked --offline`; `tools/bazelw test //:all --nocache_test_results --repository_disable_download`; `tools/check-build-parity.sh`.

- [ ] 9.2 Record the deletion in the docs: `docs/architecture/events.md` and `docs/testing.md` name the SQLite store as the cache and no longer name a memory or redb event store.

  Verify: `grep -rn -i "event-store-memory\|event-store-redb\|redb event store" docs/ crates/*/README.md examples` is empty (publications-redb excluded); `tools/cargow test --workspace --doc --locked --offline` passes.
