**Before starting:**

**Current state (Sep 14, revised for the landed world).** The post-EOSE merge deletion already landed (master ac31741: `Shared::merge`, `open_merged_wire`, `Wire::asked` gone — but `growable`/`added` remain in use by `add_reader` and are yours to rework in 4.1). `save-before-delivery` landed: `Events<S: fava_event_store::EventStore>` is the cache (no clock, watch/drain API), SQLite is the only engine, and `fava-relay`'s replay already reads through the current context. `store-only-delivery` supersedes this change's per-subscription-delivery and kept-events design: a REQ forwards every wire event to the cache with NO relay-side matching decisions, joiners read the cache, and `Relay::search` (deleted here) returns per that change's provenance spec. Line numbers below predate these landings — find named functions instead.
- `event-cache-stores` must be archived: `ls openspec/changes/archive | grep event-cache-stores` is not empty, and `git grep -n seen_on -- crates/fava-relay/src/context.rs` is not empty (task 1.1 deletes it). `save-before-delivery` lands after this change.
- Work in a git worktree.

**Tests that fail first.** Every test added in group 2 must fail on the code after group 1 and before group 3. Record each failure's output under "Before" in `openspec/changes/relay-subscription-sharing/verification.md`. If one passes, stop for review.

**Commands.** Filters use nextest's `-E` expression syntax. Relay subscriptions a test needs as separate REQs are written one after another: the test reads each REQ frame before making the next REQ.

## 1. A REQ yields no events

- [x] 1.1 In `crates/fava-relay` (design decisions 5, 6):
  - `ReqItem` becomes `Eose` and `Closed(String)`; `run_pipeline`'s event arm forwards every event the relay sends to `context.accept` with no relay-side matching decisions (store-only-delivery decision 3 — the cache applies the rules), and nothing else;
  - delete `Shared::deliver`, `Reader::seen` and its clearing in `disconnect`, and `Relay::search` (store-only-delivery re-introduces search per its provenance spec — do not preserve the old event-yielding one);
  - delete `Relay::req`'s `seen_on` call, `finish_replay`, `Reader::replaying`, `Reader::held`, `Cache::seen_on`, its `Events` impl and `ContextInner::seen_on`;
  - in `tests.rs`, delete `event_of` and `search_yields_what_the_relay_returns_even_without_the_text`, and rewrite each test that reads events from a REQ to check `h.events`:
    - `events_then_eose_with_each_event_stored_when_yielded` as `events_are_in_the_cache_when_eose_is_yielded` ("Events then EOSE");
    - `events_not_matching_the_filters_are_neither_stored_nor_yielded` as `every_event_the_relay_sends_reaches_the_cache_and_the_req_yields_nothing` (the cache receives even out-of-REQ events and applies its own rules; the REQ yields only Eose/Closed);
    - `a_late_joiner_gets_what_the_relay_already_sent_then_eose` as `joining_an_answered_subscription_yields_eose_at_once`, with `nothing_written` ("Joining a REQ already answered");
    - `a_growing_req_asks_only_for_what_it_adds`: C is in `h.events`, and the grown REQ yields EOSE after C's EOSE;
    - `fifty_additions_leave_one_req_per_shape_after_eose`: counts notes in `h.events` instead of yielded ones;
  - add `an_event_is_offered_once_however_many_reqs_hold_its_subscription` ("Many REQs on one relay subscription"): 1,000 `req`s with equal filters, one EVENT, and a counting `EventAcceptor` sees one accept.

  Verify:
  - `git grep -n -E "seen: HashSet|\.seen\.|held: Vec|\.held|finish_replay|replaying|fn deliver|\.deliver\(|fn search" -- crates/fava-relay/src` is empty;
  - `tools/cargow nextest run -p fava-relay --lib --locked --offline` passes.
- [x] 1.2 Move the callers off `ReqItem::Event`:
  - `crates/fava-subscriptions/src/lib.rs` loses its `ReqItem::Event(_) => {}` arm (`:985`);
  - `crates/fava/tests/autonomous_relay.rs:115` loses its `ReqItem::Event` arm, and `crates/fava/tests/shutdown_release.rs:239` asserts the REQ ends with no item;
  - the five e2e apps read what the relay sent through `fava.subscribe`, and their READMEs stop naming the `ReqItem` stream:
    - `publish-as-account` (`main.rs:166`, `README.md:50`)
    - `reactive-feed` (`main.rs:233`)
    - `relay-auth` (`src/main.rs:201`, `README.md:29`)
    - `relay-query-routing-explorer` (`src/main.rs:288`, `README.md:23`)
    - `simple-groups` (`main.rs:249`)

  Verify:
  - `git grep -n -E "ReqItem::Event|Relay::search|relay\.search|seen_on" -- crates examples` finds only `crates/fava-relay/README.md` (task 6.1);
  - `tools/cargow nextest run --workspace --all-targets --locked --offline` passes;
  - `tools/bazelw test //examples/e2e/publish-as-account:e2e //examples/e2e/reactive-feed:e2e //examples/e2e/relay-auth:e2e //examples/e2e/relay-query-routing-explorer:e2e //examples/e2e/simple-groups:e2e --nocache_test_results --repository_disable_download` passes.

## 2. Tests that must fail after group 1

- [x] 2.1 In `crates/fava-relay/src/tests.rs`, add a gated `EventAcceptor` that finishes each accept only when the test releases it and records what it was offered, used through `RelayContext::new`. Add two tests for the `relay-access` scenarios "A reply from a dropped connection" and "A reply handled while reconnecting" (research probe P6):
  - `an_eose_from_a_dropped_connection_is_not_yielded`: EVENT then EOSE, drop the connection, connect again and read the re-sent REQ, then release the accept. The acceptor was offered the event, and the REQ yields no EOSE within 100 ms. Once the new connection sends EOSE, it yields EOSE.
  - `an_eose_handled_while_reconnecting_is_not_yielded`: EVENT then EOSE, drop the connection, release the accept before reconnecting. No EOSE within 100 ms, and after reconnecting, EOSE only after the new connection's EOSE.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(an_eose_from_a_dropped_connection_is_not_yielded) | test(an_eose_handled_while_reconnecting_is_not_yielded)'` fails, each with EOSE yielded early.
- [x] 2.2 Add `a_sent_subscription_is_not_merged_after_eose` ("Two answered REQs of one shape") — NOTE: this already passes (the merge is deleted at master ac31741); write it as the permanent regression test and verify it passes immediately:
  - REQ for kind 0 by Alice; await its frame and answer EOSE;
  - REQ for kind 0 by Bob; await its frame and answer EOSE;
  - `nothing_written`.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(a_sent_subscription_is_not_merged_after_eose)'` fails: a REQ carrying `since` is written (`Shared::merge`, `relay.rs:742-792`).
- [x] 2.3 Add two tests for "Covered by two relay subscriptions" and "Entirely covered":
  - `a_req_asks_only_for_what_open_subscriptions_do_not_cover`:
    - subscriptions `ids: [A, B]` and `ids: [C]`, written one after another, are answered with A, B, C and EOSE;
    - a REQ for `ids: [B, C, D]` writes one REQ with `ids: [D]`;
    - the relay sends D then EOSE on it; D is in `h.events`, and the REQ yields EOSE only after D's EOSE.
  - `a_covered_req_asks_nothing`:
    - a subscription for kind 1 by Alice and Bob gets a note from each, then EOSE;
    - a REQ for kind 1 by Bob writes nothing and yields EOSE at once;
    - "A broader filter does not cover": a REQ for kind 1 by Bob, against a relay subscription for kind 1 with no authors, writes a REQ for kind 1 by Bob;
    - "A different time range does not cover": a REQ for kind 1 by Alice with `since`, against one without `since`, writes the whole filter.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(a_req_asks_only_for_what_open_subscriptions_do_not_cover) | test(a_covered_req_asks_nothing)'` fails: the whole filters are written (`add_reader`, `relay.rs:610-635`).
- [x] 2.4 Add two tests for "Two profiles at once" and "Dropped before it is sent", on a connected relay:
  - `reqs_made_together_are_sent_as_one`: REQs for kind 0 by Alice and by Bob, made back to back, write one REQ with authors `[Alice, Bob]`, then `nothing_written`.
  - `a_req_dropped_before_it_is_sent_writes_nothing`: `relay.req(..)` dropped at once gives `nothing_written`.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(reqs_made_together_are_sent_as_one) | test(a_req_dropped_before_it_is_sent_writes_nothing)'` fails: two REQ frames, and REQ then CLOSE.

## 3. Stale replies

- [x] 3.1 Carry the connection attempt with each pipeline item (design decision 7), using the names that exist at this step:
  - the pipeline channel carries `(u64, PipelineItem)`;
  - `to_pipeline` and the non-AUTH branch of `on_closed` stamp the main connection's `attempt`;
  - `run_pipeline`'s EOSE arm calls `Shared::eose(wire, attempt)` (`relay.rs:722`), and its CLOSED arm calls a new `Shared::closed(wire, attempt, message)` that calls `close_wire` (`:795`); each checks that `conns[Main]` is ready with that attempt and applies the reply under the same lock;
  - `fail_waiting` keeps calling `close_wire` directly (`:1259`);
  - the event arm stays per event, the one arm `event-ingest-matching` replaces.

  Verify:
  - the two 2.1 tests pass: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(an_eose_from_a_dropped_connection_is_not_yielded) | test(an_eose_handled_while_reconnecting_is_not_yielded)'`;
  - the rest of the crate still passes: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'not (test(a_sent_subscription_is_not_merged_after_eose) | test(a_req_asks_only_for_what_open_subscriptions_do_not_cover) | test(a_covered_req_asks_nothing) | test(reqs_made_together_are_sent_as_one) | test(a_req_dropped_before_it_is_sent_writes_nothing))'`.

## 4. Subscriptions, references, coverage, debounce

- [x] 4.1 Replace `Wire` with `Subscription`, readers' `wires` with `holds`, and `close_wire` with `close_subscription` (design decisions 1, 2, 4).
  - `Shared::merge`/`open_merged_wire`/`Wire::asked`/`same_field` are already deleted (master ac31741); delete the remaining pre-execution machinery you replace: `growable`, `added`, `union`'s merge-era use, and anything else the new covers/references design obsoletes.
  - Add `covers(F, N) -> Cover::{All, Values, Nothing}` and the oldest-first difference in `add_reader`, against every open subscription.
  - Release references in `remove_reader` and `close_subscription`, writing CLOSE only for a sent subscription left with no readers.
  - EOSE per reader over held subscriptions.
  - Unit tests `covers_*` go in `relay.rs` for each rule of the `relay-access` requirement "A REQ asks the relay only for what its open relay subscriptions do not cover":
    - equal filters with `limit`, and with `search`;
    - unequal `limit`, and `limit` equal with differing values;
    - one set field differing with every other field equal, for each of ids, authors, kinds and a tag, both a superset and a partial overlap;
    - a missing constraint on another set field;
    - different `since`, and different `until`;
    - two set fields differing;
    - an empty intersection.
  - Rewrite `fifty_additions_leave_one_req_per_shape_after_eose` as `fifty_additions_ask_only_for_each_added_author` ("Fifty additions"): 51 REQ frames each asking only for the added author, no CLOSE, all 51 notes in `h.events`, and the last REQ yields one EOSE.
  - Add `a_shared_subscription_closes_when_its_last_req_goes` and `a_closed_shared_subscription_ends_every_req_holding_it` ("Shared until the last one leaves", "A CLOSED on a shared relay subscription", with `ids: [A, B]` and then `ids: [B, C]` written one after another).

  Verify:
  - `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'not (test(reqs_made_together_are_sent_as_one) | test(a_req_dropped_before_it_is_sent_writes_nothing))'` passes, now including 2.2 and 2.3;
  - `git grep -n -E "fn merge|open_merged_wire|asked:|\.asked|fn growable|fn added|fn same_field|struct Wire \{" -- crates/fava-relay/src` is empty.
- [x] 4.2 Add pending subscriptions and `REQ_DEBOUNCE = 5 ms` (design decision 3):
  - `State::flush_at`, one per relay, set by the first pending subscription and never moved;
  - a `run_session` select branch that calls `flush` on a ready connection;
  - `ready` flushes if `flush_at` has passed;
  - absorbing only a filter equal except for one set field's values, with `limit`/`search` only when equal (option A);
  - a pending subscription has no pipeline, and `flush` spawns `run_pipeline` with its final filters before queuing its REQ frame;
  - a pending subscription with no readers is removed unwritten.

  New tests:
  - `a_pending_req_takes_the_added_values` ("A pending REQ takes the new values"): one REQ for `ids: [A, B, C]` is written; the relay sends C on it; `h.events` holds C;
  - `reqs_made_while_connecting_are_sent_as_one_when_ready` ("Made while disconnected");
  - `reqs_made_after_the_debounce_are_sent_separately`, with `tokio::time::pause` and `advance(6 ms)` between two REQs;
  - `a_limit_combines_only_with_an_equal_filter`.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline` passes with no filter: every group 2 test now passes.
- [x] 4.3 Make `ready` and `resume_waiting` write each sent subscription's stored filters under its id, and no pending ones (design decision 8). Add `a_reconnect_resends_each_subscription_as_it_was_sent`:
  - subscriptions `ids: [A, B]` and `ids: [C]`, written one after another, and a reader for `ids: [A, B, C]`;
  - after a reconnect, exactly those two REQ frames, with their ids and filters, then `nothing_written`.

  Verify: `tools/cargow nextest run -p fava-relay --lib --locked --offline -E 'test(a_reconnect_resends_each_subscription_as_it_was_sent) | test(a_reconnect_sends_the_req_again_and_yields_a_new_eose) | test(a_challenge_is_answered_when_the_policy_agrees_and_open_reqs_are_asked_again) | test(auth_required_is_answered_inside_and_the_req_is_sent_again)'` passes.
- [x] 4.4 In `crates/fava/tests/resource_demand.rs`, `changing_one_subscriptions_authors_preserves_another_subscriptions_req` (`:333-421`):
  - delete the merged-REQ expectation (`:395-403`);
  - send `after_change` and `after_release` on `original.0`;
  - after `drop(changing)`, expect a CLOSE for `replacement.0` only;
  - after `drop(independent)`, expect a CLOSE for `original.0`.

  Verify: `tools/cargow nextest run -p fava --test resource_demand --locked --offline` passes.
- [x] 4.5 Update any other test or e2e app that expects one REQ frame per subscription made at the same instant, changing only the expected frames. `relay-auth` checks exact REQ frames (`src/main.rs:234`, `:374`, `:399`).

  Verify:
  - `tools/cargow nextest run --workspace --all-targets --locked --offline` passes;
  - `tools/bazelw test //examples/e2e/publish-as-account:e2e //examples/e2e/reactive-feed:e2e //examples/e2e/relay-auth:e2e //examples/e2e/relay-query-routing-explorer:e2e //examples/e2e/simple-groups:e2e --nocache_test_results --repository_disable_download` passes.

## 5. Coverage cost

- [x] 5.1 Add `#[ignore]` test `add_reader_cost` in `crates/fava-relay/src/tests.rs`. It measures the coverage pass: `req` p50 and p99 over 1,000 new single-filter REQs, with 10, 100 and 1,000 open single-filter relay subscriptions of one shape (design decision 2). Record the release results under "Coverage pass" in `verification.md`, with machine and build, and no threshold.

  Verify: `tools/cargow test -p fava-relay --lib --release --locked --offline -- --ignored --nocapture add_reader_cost` prints all three sizes, and `verification.md` has them.

## 6. Docs

- [x] 6.1 Rewrite each for references, coverage in one set field, the 5 ms per-relay deadline, never replacing a sent relay subscription, a REQ yielding only `Eose` and `Closed` while events go to the event cache, and no `Relay::search`. The docs say "relay subscription", never a bare "subscription", for a REQ fava writes:
  - `docs/architecture/relays.md`: the "things made from a relay" list (`:16`), "REQ" (`:27-44`), "Sharing REQs" (`:60-80`), and "Search" (`:82-86`) deleted;
  - `docs/architecture/API.md`: `search` (`:208`), `ReqItem` (`:215`) and "A REQ yields each event" (`:220-221`);
  - `crates/fava-relay/README.md:8-21` and `:32-38`;
  - `docs/architecture/resource-demand.md` "Example: a growing request";
  - `docs/architecture/subscriptions.md:145-146`, which becomes "the REQs yield no events".

  Verify:
  - `grep -n -i -E "merge|since. set to|from the cache|ReqItem::Event|search\(|## Search" docs/architecture/relays.md docs/architecture/API.md crates/fava-relay/README.md docs/architecture/resource-demand.md` is empty;
  - `grep -n "relay subscription" docs/architecture/relays.md crates/fava-relay/README.md` finds each file.

## 7. Gates

- [x] 7.1 On one unchanged tree, run every `docs/testing.md` check:
  - `tools/cargow nextest run --workspace --all-targets --locked --offline`
  - `tools/cargow test --workspace --doc --locked --offline`
  - `tools/cargow fmt --all -- --check`
  - `tools/cargow clippy --workspace --all-targets --locked --offline -- -D warnings`
  - `tools/check-build-parity.sh`
  - `tools/bazelw test //:all --nocache_test_results --repository_disable_download`

  Record each result in `verification.md` with the tree fingerprint (`git rev-parse HEAD` and `git status --porcelain | shasum`). Verify: every command exits 0, and `verification.md` lists all six with one fingerprint.
