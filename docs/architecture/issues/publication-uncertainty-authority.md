# OWN-11: assembly turns transport uncertainty into a durable ending

Status: open policy/ownership decision. Source-confirmed inherited behavior;
not introduced by REQ grouping or the OWN-10 withdrawal fix.

## Current boundary

```text
fava-relays: submitted EVENT loses its confirmed outcome
  -> RelaySendPhase::Ended(Unconfirmed)
fava::spawn_delivery_attachment
  -> record_delivery(..., DeliveryState::Stopped)
fava-publications
  -> commits terminal delivery; reconstruction does not retry it
```

The attachment's blanket `Ended(_) -> Stopped` mapping existed at `bdc0d1e`.
The old architecture text describing Stopped as AUTH-only was not implemented.
Local Released is now excluded from durable outcomes, but Unconfirmed is not.
This is source evidence, not a separate end-to-end uncertainty-policy regression.

Transport uncertainty is a fact about one send episode. Whether the durable
intention remains unfinished, retries, or ends is Publications policy. Claim
withdrawal and keeping a final outcome readable do not settle that policy.

## Decision and proof needed

Choose explicitly whether to preserve current behavior for separate follow-up or
make Publications retain uncertain intent as unfinished. Recommended: unfinished
intent with Publications-owned retry/abandonment, without immediate automatic
resend. No new durable API, retry trigger, or encoding is approved by this note.

The eventual change must prove exact event/relay/publication identity, no
fabricated acceptance/refusal, no resend caused merely by readiness or a wake,
and explicit shutdown/reopen behavior. Keep this separate from the verified
[OWN-10 lifetime correction](publication-demand-withdrawal.md).

The current decision is also recorded in the routed-REQ Pad's `discussion.md`
and the [implementation plan](../resource-demand-plan.md#separate-publication-outcome-policy-decision).
