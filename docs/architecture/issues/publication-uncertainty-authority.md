# OWN-11: Publications owns the transport-uncertainty decision

Status: historical issue, superseded by durable destination/answer state.

## Current boundary

```text
fava-relays: submitted EVENT loses its confirmed outcome
  -> RelaySendPhase::Ended(Unconfirmed)
fava-publications retained the old send episode
  -> interpreted an uncertain ending as a durable terminal outcome
```

That older outcome model is gone. Current publication persistence stores
destination URLs and only relay answers which actually exist; unanswered
destinations resume after reconstruction.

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
