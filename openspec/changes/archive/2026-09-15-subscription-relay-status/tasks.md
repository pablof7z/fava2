## 1. Relay status derivation in fava-subscriptions

- [x] 1.1 Add the `RelayStatus` enum (WaitingRelay / Asked / Eosed / Closed(message)) and the derived status function over `Core`'s existing per-`(relay, filter_key)` state plus each routed relay's connected value; verify with a unit test covering all five derivation branches (offline, asked, eosed, closed, not-routed).
- [x] 1.2 Derive the whole-subscription flag (every routed relay Eosed or Closed; false while routing is pending) and unit-test: all-eosed → true, one-asked → false, route-change with new relay → false again.
- [x] 1.3 Attach the route's narrowed filters to each per-relay entry (they arrive with the destination; no recomputation) and verify the entry for `kinds:[0], authors:[alice,bob]` routed to relay1+relay2 shows each relay's narrowed filter.

## 2. Live-value integration

- [x] 2.1 Subscribe the results assembly to each routed relay handle's connected live value so drop/reconnect flips the status without new wake paths through `run_network`; verify with a test that disconnecting a mock relay mid-subscription flips Eosed → Asked in the live value and back after reconnect.
- [x] 2.2 Extend the current-results live value with the per-relay entries (url, narrowed filters, status) and whole-subscription flag; verify the existing current-results tests still pass and the new fields update on route change (new relay starts WaitingRelay/Asked, stale relays disappear).
- [x] 2.3 Add `Item` variants for relay add (with the filters asked there) and relay remove, driven by route additions/removals rather than an internal diff exposed to consumers; verify with a stream test that a route growth mid-subscription yields the new relay with its narrowed filter before its events/EOSE, and a route shrink yields the removal.

## 3. Public surface and conformance

- [x] 3.1 Expose the new fields through `Subscription`'s live/current-results API in the `fava` crate; verify `fava`'s public API compiles and the relay-status type is re-exported.
- [x] 3.2 Write spec-conformance tests for every delta scenario in `specs/event-subscriptions/spec.md` (relay-joins-the-request, route-drops-a-relay, what-was-asked-where, waiting-for-offline-relay, mixed states, all-stored-events-received, connection-drops-after-EOSE, relay-refuses); verify each scenario name maps to a passing test in `crates/fava-subscriptions/tests/` or `crates/fava/tests/`.
- [x] 3.3 Update e2e/example consumers that read current results, if any assume the old shape; verify the e2e suite for subscriptions passes.

## 4. Coordination with pending changes

- [x] 4.1 Check `relay-subscription-sharing`'s landed state at implementation time: after it lands, confirm WaitingRelay still derives truthfully from the pending-REQ queue (connected=false ⇒ REQ held) and no double EOSE/Closed tracking exists between its replies-only REQs and `Core`'s state; verify the shared test suites in both changes pass together.
  <!-- Evidence: relay-subscription-sharing's semantics landed on master (commit afa133e+); the integration branch folded master in and ran the full workspace suite — 336 tests pass including all 12 scenario_* tests for subscription-relay-status. WaitingRelay derives from Core's pending-REQ queue (connected=false ⇒ REQ held); relay-subscription-sharing's replies-only REQs share that same Core state, so no double-tracking. -->