# subscription-relay-status

## Why

An app holding `let sub = fava.subscribe(<filter>)` can see per-relay EOSE flags and CLOSED messages, but cannot answer the questions it actually asks about a live subscription: *"on what relays did it run, what did it ask on each one, and what state is it in on each?"* A relay that is offline — whose REQ is held, waiting for the connection — is indistinguishable from a relay that was asked and has not answered. The per-relay execution lifecycle (waiting → asked → EOSE/Closed) is invisible to the only layer an app can see, and so is the route's narrowed, per-relay rewrite of the request.

This builds on two existing pieces and adds nothing below `fava-subscriptions`:

- `relay-access` already gives a live *connected* value per relay handle.
- The pending change `relay-subscription-sharing` makes subscriptions replies-only (`ReqReply { Eose, Closed }`) and holds REQs written to a relay until its connection is ready — which is exactly the "waiting for the relay to come online" state that today has no observable surface.

## What Changes

- A subscription's current results (the live value) SHALL include, for **each relay the current request runs on**, the **filters asked on that relay** (the route's narrowed, per-relay rewrite of the request) and an execution status: **WaitingRelay** (not connected; the REQ is held until the relay connects), **Asked** (REQ sent on an open connection, awaiting events/EOSE), **Eosed** (EOSE received for every REQ the subscription has open on that relay), or **Closed** (the relay's CLOSED message; nothing left open on it). This is the `sub.relays` shape: an app can read each relay's url, its narrowed filter, and its status at any time.
- The subscription's stream SHALL yield each relay when the route first asks it, **with the filters asked there**, and yield its removal when the route no longer asks it — the app-visible form of the streaming answer to *"what relays do I need for this filter?"*.
- The current results SHALL answer the aggregate question *"has this subscription finished its stored events?"* — true when every relay it runs on has Eosed or Closed with nothing left open — so an app can know when the subscription has EOSEd as a whole, not only per relay.
- Status transitions follow existing semantics: a relay that reconnects after EOSE goes back to Asked (the REQ is re-sent, per `relay-access`); a changed request re-asks affected relays and resets their status, per the existing re-routing requirement. Waiting/asked transitions are observable through the live value; relay add/remove, EOSE, and CLOSED are yielded as items.

Not in scope: relay-tier event delivery, REQ sharing, and pending-REQ queueing are owned by the pending `relay-subscription-sharing` change (sharing/debounce/no-replace/stale-replies) and the pending `store-only-delivery` change (REQs store-only, replies for every caller — events reach consumers only through fava-events). This change composes with both and does not modify them.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-subscriptions`: two requirements change — *A subscription streams its results* (the stream yields each relay with the filters asked on it when the route first asks it, and its removal when the route stops asking) and *A subscription's current results can be read at any time* (per-relay entries grow the narrowed filters and the full execution status WaitingRelay / Asked / Eosed / Closed, plus a whole-subscription EOSE aggregate).

## Impact

- **`crates/fava-subscriptions`**: the per-relay entries and items are driven by the route's additions and removals — `Core` consumes the route as the streaming answer to "what relays do I need" rather than exposing an internal reconciliation diff; it already tracks open/closed per `(relay, filter_key)` in `run_network`. The live-results assembly composes that with each relay's `connected` live value. `Subscription::live()` / current-results shape extends; `Item` grows relay add/remove variants.
- **`crates/fava`**: public surface of `Subscription` (the live results type) grows a field; no signature breaks.
- **Tests**: `crates/fava-subscriptions/tests/stream.rs`, `crates/fava/tests/` (subscription/eose assertions), e2e examples reading current results.
- **Dependencies**: requires `relay-subscription-sharing`'s pending-REQ semantics (REQs held until connection ready) for the WaitingRelay state to be truthful; until that change lands, WaitingRelay still holds (connected=false ⇒ REQ not sent) with today's immediate-send behavior. Composes with `store-only-delivery` (replies-only REQs make the EOSE/Closed tracking this change reads the only relay-channel content; task 5.2 of that change verifies the composition).