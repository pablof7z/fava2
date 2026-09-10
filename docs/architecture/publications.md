# Publications

A Publication is one durable intention to deliver one exact Nostr event. The
`fava-publications` crate owns that intention from admission through signing,
local Events acceptance, route acquisition, relay sends, and durable outcomes.
`fava` does not advance or translate this work.

## Owned state

```text
PublicationId
author
complete EventBuilder | exact signed Event
materialization state
optional accepted EventId
monotonic set of destination relay URLs
one delivery state per (PublicationId, relay, EventId)
pending-projection eligibility
```

The publication ID is not the event ID. Router identity and destination reasons
are not publication state.

## Admission and materialization

One store transaction admits the complete intent. `Committed` makes it visible;
`Aborted` proves it absent; `Indeterminate` fails the owner until the store is
reopened because the intent may or may not exist.

```text
EventBuilder
  WaitingForSigner
       |
       | Accounts::wait_and_sign(exact builder, fixed author)
       v
    Signing -------- rejection/wrong result ------> SigningRefused
       |
       v
AwaitingEventAcceptance
       |
       | Events::accept(exact signed event)
       +---- bad id/signature ---------------------> EventRefused
       +---- storage failure ----------------------> EventAcceptanceFailed
       v
    Accepted { event_id }
```

An already signed Event starts at `AwaitingEventAcceptance`. Publications retains
the Accounts signing request; Accounts owns signer waiting, validation, blocking
work, cancellation, and shutdown accounting. A recovered unsigned Publication
starts another request for its stored author without an app nudge.

Events remains the sole accepted-event owner. After Events commits, Publications
retires its pending projection and creates delivery entries. The short overlap
between those commits is intentional and restart-safe; Subscriptions correlates
the accepted event to its PublicationId without duplicating the event in each
query observation.

## Routing and destinations

For `WriteRelays::Routed`, Publications asks the shared `Routing` engine directly
for a retained Route. Each Route revision is a complete selected relay/filter
level. Publications monotonically acquires its relay URLs:

```text
route says r1          -> durable destination r1
later route says r1,r2 -> r1 unchanged; add r2
later level omits r1   -> keep acquired r1
```

This is why fallback is not removed after a later ordinary route appears.
Acquired work is history, while the Route is current discovery state.

Explicit `WriteRelays::To` bypasses Routing. The Fava boundary rejects an empty
explicit set.

## Direct relay sends

Send eligibility is owner-local:

```text
Events-accepted exact event
             x
durably acquired destination with Waiting delivery
             |
             v
      Relays::send(relay, event)
             |
             v
 Publications rereads RelaySendState and commits its interpretation
```

Publications retains one RelaySend handle per eligible delivery. It does not
export `SendDemand`, accept caller-chosen delivery states, or rely on a Fava
attachment scanning all Publications.

Relay outcomes map as follows:

| `RelaySendPhase` | Durable `DeliveryState` |
|---|---|
| `Accepted` | `Accepted` |
| `Refused` | `Refused` |
| terminal `Ended` other than local `Released` | `Stopped` |
| connecting/writing/awaiting/authenticating/interrupted | remains `Waiting` |
| `Released` caused by withdrawing demand | no new durable outcome |

The original raw `RelaySendState` remains readable from the Publication. After a
terminal result is captured, Publications releases the send handle so the relay
connection demand can disappear; it retains only a non-demanding observation.
If recording the relay fact is indeterminate, Publications truthfully becomes
`Failed`, while the raw relay result remains readable. It does not retry the
durable write or pretend the relay send failed.

Post-submission connection loss or reply timeout is still an unconfirmed terminal
relay outcome and therefore becomes durable `Stopped`. This policy is unchanged
by the ownership refactor; redesigning delivery uncertainty requires a separate
decision.

Restart reconstructs only unfinished Waiting deliveries. Accepted, Refused, and
Stopped deliveries are not resent.

## Terminality

For fixed explicit destinations, `is_terminal()` is true when materialization has
ended or every exact delivery is Accepted, Refused, or Stopped.
`all_destinations_accepted()` is stricter and requires a non-empty set whose every
delivery is Accepted. Routed Publications are not terminal because their retained
Route can still add a destination.

Dropping an app-facing Publication handle is observation release, not
cancellation. Durable intent and owner-held requests remain until their defined
ending or Publications shutdown.

## Persistence migration

Older records contain numeric destination reasons `0..4`. The decoder accepts
and discards that optional legacy field. New writes keep the compatible private
wire field empty; no public type or consumer interprets it. Opening alone does not
rewrite a ledger. Downgrades require restoring a backup made for the older binary;
old-binary compatibility is not promised.

## Ownership summary

| Owner | Responsibility |
|---|---|
| Accounts | wait for signer, sign exact unsigned event, validate result |
| Events | validate and store accepted events |
| Routing | stream selected relay/filter assignments |
| Publications | durable intent, acquired relays, send handles, durable delivery interpretation |
| Relays | connection demand, AUTH, wire attempt, raw outcome |
| Fava | construction, API delegation, composed shutdown only |
