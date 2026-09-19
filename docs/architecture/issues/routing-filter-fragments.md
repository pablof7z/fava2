# OWN-07: selected destinations lose relay/filter assignment

Status: closed in `04df027`, with exact-fragment real-loopback proof and stable
workspace/E2E acceptance. See [final evidence](../resource-demand-plan.md#final-integrated-acceptance).
The structural gap and candidate checkpoints below are historical.

Contract: [one request, two routed fragments](../resource-demand.md#example-one-request-two-routed-fragments).

## Baseline flow and evidence

This section describes `bdc0d1e`, before attributed portions were introduced.

In `fava-routing`, [DestinationProposal](../../../crates/fava-routing/src/lib.rs#L182)
contains a relay and reason. A
[SelectedDestination](../../../crates/fava-routing/src/lib.rs#L220) contains a
relay and merged contributor attributions. Neither carries the filter fragment
assigned to that relay.

In `fava-subscriptions`, [Node::read_demand](../../../crates/fava-subscriptions/src/lib.rs#L928)
iterates selected destinations and, for each destination, all filters in the
request. That is a relay-by-filter cross product, not a set of retained
relay/filter assignments.

For a single request containing `kinds: [0], authors: [alice, bob]`, selecting
relay1 and relay2 therefore does not express this distinction:

| Destination | Intended assignment | Current expansion of that request |
| --- | --- | --- |
| relay1 | `kinds: [0], authors: [alice]` | `kinds: [0], authors: [alice, bob]` |
| relay2 | `kinds: [0], authors: [bob]` | `kinds: [0], authors: [alice, bob]` |

This describes what happens if both destinations are selected for that request;
it does not claim every router always selects those two destinations.

## Why this is architectural

The routing/execution boundary cannot communicate the decision the execution
owner needs to retain. Subscriptions receives a destination set and reconstructs
broader demand; the original assignment is not available to preserve.

Manually asking the app for two separate queries can express the desired wire
work, but moves routing fragmentation into the consumer. It does not fulfill
transparent fragmentation of the single logical query.

## Responsibility correction

Routing policy calculates relay-specific filter assignments with attribution.
Subscriptions admits those assignments as retained demands belonging to the
logical request. Relay operation management shares compatible resulting REQs.
Routing remains pure and does not acquire connections or execute subscriptions.

Compose attributed assignments per filter portion and select a subset of proposed
relays. A usable hit can start acquisition before EOSE. For an uncovered author,
fallback becomes eligible after applicable ordinary initial checks finish; Alice's
hit cannot suppress Bob's fallback. Processed-empty, pending and failed support
remain distinct. A fallback router supplies candidates, not an executor or DSL.

Subscriptions accumulates admitted assignments for the logical request. If Bob's
10002 arrives later, add its selected relay and retain his acquired fallback.
Preference omission is not withdrawal. Final logical release cleans both, plus
supporting queries. Repeated routes do not duplicate claims; late routes cannot
revive a closed generation.

Preserve native constraints and bounds. Initially split finite author sets only
on unbounded filters; limited filters remain indivisible. Preserve explicit-relay
bypass and publication routing semantics: read fragmentation does not split or
resign a publication event. Remove the destination-by-original-filter expansion
rather than keeping it as an alternative execution path.

Execution: [milestone 3](../resource-demand-plan.md#milestone-ladder), together
with [OWN-04](subscription-demand-admission.md) admission and logical separation.

Candidate: `RouteRequest::portions` preserves exact assignments through router
declarations and `SelectedDestination`; Subscriptions retains bounded ordinary
and fallback acquisitions separately. The old destination/filter expansion is
removed. Public loopback tests pass exact fragments, cache-before-handshake,
EOSE-gated fallback, later ordinary addition with fallback still receiving,
and final cleanup. See [commands and limits](../resource-demand-plan.md#routed-acquisition-and-composed-wire-behavior-focused-candidate-proof).

## Closure criteria

- The single Alice/Bob query yields the Alice-only filter on relay1 and the
  Bob-only filter on relay2, verified at the relay operation or wire boundary.
- Routes arrive at different times; selected hits start without waiting for all
  discovery. Bob fallback waits for Bob's applicable ordinary initial checks,
  then survives alongside a later ordinary Bob acquisition with attribution.
- Final logical release removes all acquired claims. Repeated proposals create
  no duplicate claims; obsolete calculations cannot revive a closed request.
- Multiple router contributions have explicit fragment composition rules;
  fallback cannot silently discard or broaden an assignment.
- Explicit-relay queries continue to bypass routing as contracted.
- Local typed query results and occurrence/source requirements remain correct
  when acquisition is fragmented or shared.
- Cached kind-0 results appear while offline, independently of routing. Cached
  Alice 10002 creates Alice's relay demand; unavailable connections retain demand
  and recover without app resubscription. Supporting EOSE does not close its REQ.
- The app supplies the original logical query, not a hand-assembled set of
  transport-specific queries used to make the acceptance test pass.
