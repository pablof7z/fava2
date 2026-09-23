## 1. Confirm the one bending invariant

- [x] 1.1 Confirm design.md Decision 7 before code: a single-REQ relay reads `WaitingRelay` instead of `Asked` after a post-EOSE disconnect and inside the 5 ms send debounce. Verify the `Connection drops after EOSE` and `Every REQ is waiting` delta scenarios, plus the current test and explorer call sites; a mixed Eosed/WaitingRelay fold SHALL read Asked.
- [x] 1.2 Re-read `relay-req-current-state`'s delta on `relay-access` as landed and confirm `ReqState` still matches design.md - Context; verify by naming, for each `RelayStatus` variant, the `ReqState`s the fold maps to it, and record that mapping as a comment on the fold

## 2. Failing tests first

- [x] 2.1 Add a test that a subscription's results are correct while its `reported` view is arbitrarily stale, asserting `Core::results` never reads it; verify it fails against today's `NetworkState::results`
- [x] 2.2 Add a test that a request change keeping relay1's filter neither releases relay1's REQ nor yields `RelayRemoved`/`RelayAdded` for it, that every REQ the new request wants is held before any unwanted REQ is released, and that no waiting period separates the two; verify it fails against `REQ_HANDOFF_GRACE`
- [x] 2.3 Add a test that two REQs closing on one relay yield `Item::Closed` twice with the same message, that a relay leaving and re-entering Eosed yields `Item::Eose` twice, that two filters on one relay yield one `RelayAdded` with both, and that a relay whose filters change yields no add or removal; verify each against today's behavior so the diff granularity is held to it
- [x] 2.4 Add a test that a relay's `Item::Eose` is yielded after every Event that relay sent before its `EOSE`, driving the relay so EOSE becomes readable while the combined event opening advances; verify it fails when the ordering from design.md Decision 3 is reversed.
  - Not discriminating: the interleaving is a race, and the test passed with the read order reversed (5 of 5 runs). The order is guaranteed by `Core::sync` reading held states first, not by this test.
- [x] 2.5 Add a test that a REQ released because the request changed can no longer affect results even if its relay answers afterwards, with no reply queue involved; verify it replaces `replies_follow_the_applied_request_number_and_seed_late_readers` (`crates/fava-subscriptions/src/lib.rs:2781`)
- [x] 2.6 Add a test that dropping the last holder releases the route and every REQ at that point, without the network task running again and without a grace period; verify it fails while release depends on the task's exit path
- [x] 2.7 Add tests that both a subscription with no relay network and a relay-backed subscription whose resolved relay work is disabled report no relay, read `eose == true` from the first read and start no relay task, including when opened after `Subscriptions::shutdown`; verify a relay-enabled subscription still reads `eose == false` until its first network pass. This pins `Held::request_number` and preserves or absorbs `relayless-subscription-opening`.
- [x] 2.8 Preserve account-scoped connection identity: two subscriptions using one URL with different `SubscribeOptions::account` values open different relay connections, no-account and account-scoped reads are distinct, and the same account shares one connection while keeping distinct REQs. Verify with the existing account-scoped stream tests.

## 3. Held demand replaces the mirrored network state

- [x] 3.1 Introduce `Held { request_number, route, reqs: BTreeMap<ReqKey, HeldReq> }` and `HeldReq { relay, filters, req }` in `CoreState`, seeded `request_number: 1` when there is no relay network or resolved relay work is disabled and `0` otherwise, alongside the existing `NetworkState` so the tree still builds; guard the relay task on that same condition and verify `cargo check -p fava-subscriptions` and task 2.7 pass
- [x] 3.2 Make `run_network` build and install `Held` each pass - moving still-wanted `HeldReq`s out of the current one, taking a new `Req` for each new `ReqKey` through `network.relays.relay_for(relay, core.options.account)`, reusing the route when the applied filters did not change - drop the previous `Held` outside the lock, and `core.sync()` after installing; verify tasks 2.2, 2.6 and 2.8 pass
- [x] 3.3 Keep `wanted` computation unchanged: applied filters crossed with the route's current destinations and with `SubscribeOptions::on_relays` read as the fixed set captured at subscribe; verify the `Reading only from group hosts` and `Nothing liked yet` scenarios still pass and no live relay set is introduced
- [x] 3.4 Replace the network task's `received.recv()` select arm with a change cursor derived over the held REQs' state values, rebuilt each pass with the held set, that calls `core.sync()` on wake; verify a REQ reaching `EOSE` both queues `Item::Eose` to a `Subscription::next()` reader and wakes a `Subscription::live()` holder, with no `Req` observed anywhere else in the crate

## 4. Derive relay results

- [x] 4.1 Rewrite `relay_status` (`lib.rs:1545`) to fold `&[ReqState]` per design.md - Decision 2 and delete `EoseState` and `relay_is_eosed`; verify `relay_status_is_derived_for_every_request_branch` (`lib.rs:3198`), rewritten over `ReqState`, covers every branch
- [x] 4.2 Write `Core::results`' relay half: read `Held` and one `Level<ReqState>` per held `Req` under one lock, fold per relay, and derive `eose` as `Held::request_number == CoreState::request_number` and every relay Eosed or Closed; verify `whole_subscription_eose_is_derived_from_all_current_relay_statuses` (`lib.rs:3235`) is unchanged and the `The request has changed and the route has not answered` scenario passes
- [x] 4.3 Point `Core::results` and `Core::add_reader` at the fold and delete `NetworkState::results`; verify task 2.1 passes and the `What was asked where`, `Different relays in different states` and `A relay refuses the request` scenarios pass unchanged

## 5. Relay items from the change stream

- [x] 5.1 Add `reported` to `CoreState` and extend `Core::sync` to queue `RelayAdded`/`RelayRemoved`/`Eose` per relay and `Closed` per `ReqKey` from the difference against the freshly folded view, then replace `reported`; verify task 2.3 passes
- [x] 5.2 Read the `Req` levels before advancing the combined event opening in `sync` and queue relay items after that advance's event items; verify task 2.4 passes
- [x] 5.3 Keep `Core::replies` as the single relay-view input, renamed `relay_view`, bumped by `sync` when the relay view changed, and delete `Core::connected` and `Core::network_changed`; verify a `Subscription::live()` holder awaiting changes is woken by a relay transition and by nothing else new
- [x] 5.4 Rebase this relay-only change after `one-event-level`: keep its `EventRecord` current value, accepted-Watch/Publications opening and bounded event reader queues unchanged; verify every one-level event scenario passes without a relay-specific observation path.

## 6. Delete the removed machinery

- [x] 6.1 Delete `Core::reply`, `Core::network_changed`, `Core::connected`, `handle_replies`, `reply_token_matches`, `relay_is_eosed`, `relay_filters` (`lib.rs:1851`), `NetworkState`, `OpenReq`, `ClosedReq`, `EoseState` and `CoreState::network`; verify `cargo check -p fava-subscriptions` passes with no dead-code allowance added and a grep for each name returns only its absence
- [x] 6.2 Delete the per-REQ forwarding task, its mpsc channel, `next_token`, the `retry`/`deferred` queues, the abort handles and the task's exit-time abort loop; verify no `tokio::spawn`, `AbortHandle` or `mpsc` remains in the relay path of `fava-subscriptions`
- [x] 6.3 Delete `REQ_HANDOFF_GRACE` and its sleep, and move `REQS_OPENED` to the site where a new `Req` is taken in `Held` construction; verify by grepping for `REQ_HANDOFF_GRACE` and by `simultaneous_identical_subscribes_converge_on_one_core` (`lib.rs:3128`) passing on its `REQS_OPENED` assertions
- [x] 6.4 Verify against the relay fixture the wire order when a request change replaces an uncovered REQ on one relay, record what the wire shows, and get that result reviewed before this group is considered done (design.md - Risks, second item)
  - Observed against the relay fixture: an uncovered replacement writes the old CLOSE before the new REQ; add-before-release holds in `Held`, and no sent REQ is merged or narrowed. Accepted.

## 7. Whole-system verification

- [x] 7.1 Update `scenario_connection_drops_after_eose` (`crates/fava-subscriptions/tests/stream.rs:932`) to expect `WaitingRelay` after the disconnect and `Asked` after the REQ is written again, per task 1.1; verify the `Waiting for an offline relay` test (`stream.rs:820-850`) needs no edit because it already waits for the REQ to be written
- [x] 7.2 Run the `fava-subscriptions` unit tests and `crates/fava-subscriptions/tests/stream.rs` in full; verify no expectation other than 7.1's and the tests replaced in group 2 changed
- [x] 7.3 Run the workspace tests and confirm `crates/fava/tests/{resource_demand,shutdown_release,routing,scoped_api,autonomous_relay}.rs`, `crates/fava-router-hints/tests/routed_reads.rs` and `examples/e2e/simple-groups` pass with no edit to their expectations
- [x] 7.4 Run `crates/fava/tests/multiplexing.rs` and confirm the fan-in/fan-out thresholds hold and that repeated `results()` with no change folds once (design.md - Risks, fourth item)
- [x] 7.5 Build and run `examples/e2e/relay-query-routing-explorer` with no source change and confirm its filters, close messages and Eosed/Closed labels read as before, with `waiting-relay` in place of `asked` only in the two cases from task 1.1
- [x] 7.6 Run `cargo fmt --check`, clippy, the doc tests and `openspec validate --strict`, and update `docs/architecture/subscriptions.md` if it describes the removed machinery or the two changed status readings
