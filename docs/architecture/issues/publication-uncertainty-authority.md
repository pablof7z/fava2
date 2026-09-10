# OWN-11: Publications owns the transport-uncertainty decision

Status: closed as an ownership defect by direct resource composition. The
existing `Unconfirmed -> Stopped` product policy is deliberately unchanged.

## Current boundary

```text
fava-relays: submitted EVENT loses its confirmed outcome
  -> RelaySendPhase::Ended(Unconfirmed)
fava-publications retains RelaySend
  -> rereads RelaySendPhase::Ended(Unconfirmed)
  -> commits DeliveryState::Stopped; reconstruction does not retry it
```

The facade attachment and caller-selected `record_delivery` transition are gone.
Publications now makes the mapping at its own durable policy boundary. Local
`Released` is excluded from durable outcomes; Unconfirmed remains Stopped.

Transport uncertainty is a fact about one send episode. Whether the durable
intention remains unfinished, retries, or ends is Publications policy. Claim
withdrawal and keeping a final outcome readable do not settle that policy.

## Disposition

The architectural question is resolved: transport reports facts and Publications
owns their durable interpretation. Changing Stopped to unfinished intent would be
a separate product/retry change with its own persistence and abandonment rules.

Regression coverage proves exact event/relay/publication identity, no fabricated
acceptance/refusal, final-result readability, no replay of accepted/stopped
deliveries, and release of relay demand after the terminal result.

The current decision is also recorded in the routed-REQ Pad's `discussion.md`
and the [implementation plan](../resource-demand-plan.md#separate-publication-outcome-policy-decision).
