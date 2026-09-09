# OWN-07: selected destinations lose relay/filter assignment

Status: open structural gap against the intended routed-query example.
Source-confirmed representation and expansion; no wire-level Alice/Bob test
was executed in this documentation pass.

Contract: [one query, two routed fragments](../resource-demand.md#example-one-query-two-routed-fragments).

## Current flow and evidence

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

Define how assignments compose across contributors, fallback choices, changing
route knowledge, and explicit relay requests. Preserve existing publication
routing semantics: this read-fragment requirement does not imply splitting or
resigning a publication event.

## Closure criteria

- The single Alice/Bob query yields the Alice-only filter on relay1 and the
  Bob-only filter on relay2, verified at the relay operation or wire boundary.
- A changed assignment replaces only obsolete claims and retains request,
  contributor, and source attribution.
- Multiple router contributions have explicit fragment composition rules;
  fallback cannot silently discard or broaden an assignment.
- Explicit-relay queries continue to bypass routing as contracted.
- Local typed query results and occurrence/source requirements remain correct
  when acquisition is fragmented or shared.
- The app supplies the original logical query, not a hand-assembled set of
  transport-specific queries used to make the acceptance test pass.
