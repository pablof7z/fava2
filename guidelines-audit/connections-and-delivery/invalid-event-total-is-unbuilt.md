# Apps cannot see a relay's invalid-event total

**Approved behavior, unbuilt.** The user asked for a single total on each relay, named
`invalid_events()`, for events whose ID or signature fails verification. The total would let
an app see what its relay sent across different requests and reconnects. The relay specification
records the decision and leaves the handoff open. The events specification still calls flagging
the relay an open idea. [User decision](../../docs/specs/relays.md#L922)
[Relay design and open handoff](../../docs/specs/relays.md#L1735)
[Events spec](../../docs/specs/events.md#L1506)

`fava-events` checks an arriving event and drops it if verification fails. Its public entry point
returns no result, and the relay's existing follow-up receives the same empty result when an event
is invalid, deleted or expired. The available result therefore cannot drive an accurate count.
[Event input](../../crates/fava-events/src/lib.rs#L120)
[Verification outcome](../../crates/fava-events/src/lib.rs#L236)

## Advice

Record the per-relay total as a settled requirement in both specs. Keep one verification in
`fava-events` and one count on the originating relay. Leave the choice of how to communicate
the verification failure open. Keep deleted and expired events out of the count, and leave how
to react to the total with the app. Constitution I and II apply.
