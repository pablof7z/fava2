## 1. Give a REQ its state in `fava-relay`

- [ ] 1.1 In `crates/fava-relay/src/relay.rs`, add public
  `ReqState { WaitingRelay, Asked, Eosed, Closed(String) }`
  (`Debug + Clone + PartialEq + Eq`) and give each `Reader` a
  `fava_live::Value<ReqState>` created with the state computed at attach time.
  Add one private function that computes a reader's state from its `holds`, the
  relay subscriptions' `pipeline`/`eosed`, and the main connection's `ready`
  flag, applying the precedence `Closed` > `WaitingRelay` > `Asked` > `Eosed`
  from design.md. Verify it compiles with
  `tools/cargow build -p fava-relay --locked --offline`.
- [ ] 1.2 Add `Req::state(&self) -> Live<ReqState>` returning a view of that
  reader's value, and remove `ReqItem`, `impl Stream for Req`, `Req::next`,
  `Reader::items` and `Reader::eose_sent`. Export `ReqState` and drop `ReqItem`
  from `crates/fava-relay/src/lib.rs`. Verify with
  `tools/cargow build -p fava-relay --locked --offline`.
- [ ] 1.3 Recompute and publish the state at every point that changes a reader's
  facts — `add_reader`, `flush`, `eose`, `close_subscription`, connection ready,
  `disconnect`, and shutdown — replacing only when the computed state differs
  from the current one, using `Value::replace` under the relay's `Mutex<State>`
  and dispatching the returned notifications after the guard is dropped. Close a
  reader's value when its `Req` is dropped, when the relay shuts down, and
  immediately for a `Req` made on a shut-down relay. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.
- [ ] 1.4 Preserve account-scoped authentication truth: a successfully answered
  `auth-required:` refusal leaves the REQ `Asked`; a re-ask after AUTH on that
  connection does not move an already `Eosed` REQ; and a REQ actually refused
  because its required-account policy declines, names another account or cannot
  sign reads terminal `Closed(message)`. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.

## 2. Cover the state in `fava-relay` tests

- [ ] 2.1 Convert every `crates/fava-relay/src/tests.rs` assertion on
  `ReqItem::Eose` / `ReqItem::Closed` to read `Req::state()`, preserving what
  each test proves. Verify with
  `tools/cargow nextest run -p fava-relay --locked --offline`.
- [ ] 2.2 Add tests for each scenario in this change's `relay-access` delta that
  no converted test already covers: `WaitingRelay` while disconnected,
  `WaitingRelay` during the 5 ms pending deadline, a state read only after the
  answer arrived, `WaitingRelay` while one hold is still pending, `Asked` with
  one of two holds eosed, drop-after-`Eosed` going `WaitingRelay` then `Asked`
  then `Eosed`, a wake on change, `Closed` read when `EOSE` and `CLOSED` arrive
  before the reader runs, `Closed` terminal, a closed value for a REQ made on a
  shut-down relay, a closed value when the relay shuts down mid-REQ, and the
  required-account success, decline, mismatch and unsignable cases from 1.4.
  Verify with `tools/cargow nextest run -p fava-relay --locked --offline`.

## 3. Migrate the callers

- [ ] 3.1 In `crates/fava-subscriptions/src/lib.rs`, replace the per-REQ
  forwarding loop (`while let Some(item) = req.next().await`) with one that
  observes `Req::state()` and forwards `Eosed` and `Closed(message)`
  transitions into the existing reply queue, ignoring `WaitingRelay` and
  `Asked` and ending when the value closes. Change `Core::reply` and the reply
  queues to carry `ReqState` instead of `ReqItem`. Leave the per-relay status
  model, `eose_revision`, `connected.revision()` pairing, routing, and reader
  items unchanged. Verify with
  `tools/cargow nextest run -p fava-subscriptions --locked --offline`.
- [ ] 3.2 Re-export `ReqState` instead of `ReqItem` from `crates/fava/src/lib.rs`
  and convert its in-crate REQ test (around `crates/fava/src/lib.rs:1500`) to
  read the state. Verify with
  `tools/cargow nextest run -p fava --locked --offline`.
- [ ] 3.3 Convert `crates/fava/tests/autonomous_relay.rs` and the shutdown
  assertion in `crates/fava-transport-websocket/src/lib.rs` (which asserts the
  retained REQ ended by reading `None`) to read `Req::state()`, asserting a
  closed state value for shutdown. Verify with
  `tools/cargow nextest run -p fava -p fava-transport-websocket --locked --offline`.
- [ ] 3.4 Convert `examples/crates/event-samples/src/lib.rs` and any other
  example reading `ReqItem` to the state door, keeping each example's reported
  output meaning. Verify with
  `tools/cargow nextest run --workspace --locked --offline`.

## 4. Update the prose

- [ ] 4.1 Update `crates/fava-relay/README.md` (its REQ example and the
  "yields only `Eose` and `Closed`" line) and the REQ paragraph of
  `crates/fava/README.md` to the state door. Verify by rereading both files for
  any remaining `ReqItem` or `req.next()` mention.
- [ ] 4.2 Update `docs/architecture/API.md` (lines around 106 and 242),
  `docs/architecture/relays.md` (the REQ example and the `Closed` line),
  `docs/architecture/resource-demand.md` (the "yields `Eose`" line), and
  `docs/architecture/subscriptions.md` where it describes what a REQ yields, so
  the state is the only documented REQ door and the four state names are
  defined once. Verify with
  `grep -rn "ReqItem\|req.next()" docs crates/*/README.md examples` returning
  nothing.

## 5. Verify the whole change

- [ ] 5.1 Run `tools/cargow nextest run --workspace --locked --offline`,
  `tools/cargow clippy --workspace --all-targets --locked --offline`, and
  `tools/check-build-parity.sh`, and confirm all pass.
- [ ] 5.2 Run `openspec validate relay-req-current-state --strict` and confirm
  it passes.
- [ ] 5.3 Confirm `subscription-demand-composition` remains the sole follow-on
  owner of subscription relay-state derivation and preserves
  `SubscribeOptions::account` when acquiring each relay identity; this change
  SHALL NOT add subscription-owned state or alter account-scoped pooling.
