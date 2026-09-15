## Context

`Core` in `fava-subscriptions` already tracks per-`(relay, filter_key)` REQ state in `run_network`: which keys are open, which have EOSEd (via `ReqReply::Eose` after `relay-subscription-sharing` lands), and which the relay Closed (the `closed` map, subscriptions.rs:858). `relay-access` already gives a live *connected* value per relay handle. The gap is composition: nothing joins "connection state" with "REQ execution state" into the per-relay status the subscription's live results expose, and nothing derives the whole-subscription flag.

The live-results assembly today (`Core`'s results/reply path) reports per-relay EOSE flags and CLOSED messages; it has no notion of waiting/asked.

## Goals / Non-Goals

**Goals:**
- One source of truth for per-relay execution status inside `Core`, composed from two inputs fava already has: the relay handle's connected value and `run_network`'s REQ state.
- Status readable through the existing live-value machinery (`Subscription::live()` / current results) with no new polling, channels, or wake sources beyond the existing live/reactive plumbing.

**Non-Goals:**
- No change to `fava-relay` or `fava-events` requirements (see proposal: relay-side behavior is owned by `relay-subscription-sharing` and `relay-access`).
- No new stream items: WaitingRelay/Asked transitions are live-value-only; EOSE/CLOSED items stay as they are.
- No per-REQ granularity: status is per relay, aggregating every REQ the subscription has open on it.

## Decisions

### 1. Status is derived, not stored as a fourth state machine
`Core` keeps its existing per-`(relay, filter_key)` maps (open / eosed / closed) untouched and derives each relay's status on read:

- relay not in the current route → not listed;
- relay connected=false → **WaitingRelay**;
- relay connected, no open key EOSEd yet → **Asked**;
- every open key on that relay EOSEd → **Eosed**;
- no open keys and at least one closed key → **Closed(message)** (last message wins).

*Why not a stored enum updated by transitions:* a stored state duplicates information that the two existing inputs already determine; a reconnect or route change would need transition handlers that can drift from the real REQ state. Deriving on read makes reconnect-after-EOSE (`Asked` again) fall out of `connected` becoming false, with zero bookkeeping. *Alternative rejected:* pushing connection state into `run_network`'s REQ loop — it would make the REQ task depend on relay lifecycle it does not own.

### 2. The connected value is observed live, not sampled
The results assembly subscribes to each routed relay handle's connected live value (the same `Live` machinery other results use), so a status flip (drop, reconnect) updates the live value without any new wake path through `run_network`.

### 3. The whole-subscription flag is derived from the same status set
True iff every listed relay is Eosed or Closed. Relays are listed from the current route, so a route change recomputes it; new relays start WaitingRelay/Asked and the flag falls to false until they answer — consistent with the existing "not EOSEd until the new REQs are answered" requirement.

### 4. The route is the streaming answer; relay entries and items are driven by its additions and removals
`Core` does not invent a second reconciliation surface for the app. The route is already a live value that grows as discovery proceeds (resource-demand: "a route only grows while held"); the subscription treats each destination addition as *"ask this relay with these narrowed filters"* — creating the per-relay entry (url, filters, status) and holding `relay.req(narrowed)` — and each removal as the entry's end, yielding the relay-remove item and closing the REQ. The internal `wanted` diff in `run_network` remains an implementation detail; the app-facing shape is the addition/removal stream plus the derived live value. *Alternative rejected:* exposing snapshot diffs of an internal map — the app wants "a relay joined/left the request", not "reconcile this diff".

### 5. Status lives in the results type, not the item type
The current-results live value grows a per-relay status map (`BTreeMap<RelayUrl, RelayStatus>`) and a boolean; `Item` gains nothing. The EOSE/CLOSED items already cover the stream-observed transitions; waiting/asked are ambient state, and item-izing them would bloat every stream consumer.

## Risks / Trade-offs

- [Pending `relay-subscription-sharing` not yet landed: REQs are sent immediately, not held until connect] → WaitingRelay is still truthful (connected=false ⇒ not sent), only short-lived. No code path depends on the queueing behavior; the derived status is correct under both.
- [Two subscriptions' statuses double-count pool-level connection state] → statuses are per-subscription views of shared relay connections; no extra connections or demand are created by observing `connected`, which `relay-access` already guarantees is a live value on the handle.
- [Aggregate flag could mislead when a route is still being computed (no relays listed yet)] → the flag is defined over listed relays; with none listed it reads false unless the request routes nowhere, where an empty route makes it vacuously true. `Core` already knows when routing is pending; the flag reads false while any part of the route is unresolved.