## Context

See `proposal.md` - Why. What matters for the approach:

- `run_network` (`crates/fava-subscriptions/src/lib.rs:1949-2177`) rebuilds a
  `wanted: BTreeMap<ReqKey, (RelayUrl, Filter)>` from the applied request's
  filters, the route's destinations and the fixed explicit relay set, then
  reconciles it against `NetworkState::{open, closed}` by spawning and aborting
  forwarding tasks. `ReqKey` is `(RelayUrl, filter_key(&Filter))`.
- Relay replies arrive on an mpsc channel, are matched against a per-REQ
  `token`, and are applied by `Core::reply` (`lib.rs:1469`), which can refuse
  them (wrong request number) and so needs `retry`/`deferred` queues.
- `NetworkState::results` (`lib.rs:1785`) reconstructs each `RelayStatus` from
  the copied `OpenReq::eose_revision` against `OpenReq::connected.revision()`
  and from `ClosedReq::{message, sequence}`.
- `Core::sync` (`lib.rs:1187`) is already the single place that brings results
  up to date and queues one item per change to every reader. After
  `one-event-level`, its event side advances the one combined current value
  before relay items are queued.
- Relay items reach a stream reader only through `ReaderState::push` plus its
  waker: `Core::poll_next` (`lib.rs:1407-1427`) does not call `sync`. Holders
  of the derived `Live<Results>` are woken instead through `Core::inputs`,
  which today carries `watch_changes`, `replies` and `connected.all()`
  (`lib.rs:620-630`). Both paths have to keep working.
- `Route` is already a demand handle with a current level (`Route::live`,
  `Route::snapshot`), and its destinations are add-only while it is held.
- `fava-live` gives `Level<T>` (value and revision read together) and
  `Live::derived`, whose input set may itself be chosen from the value of
  another input (`openspec/specs/derived-values/spec.md`).

Consumed contract, from `relay-req-current-state`'s delta on `relay-access`:
`Req::state()` is a live `ReqState` of `WaitingRelay`, `Asked`, `Eosed` or
`Closed(String)`; `Closed` is terminal and the REQ then holds nothing;
`WaitingRelay` covers "not connected", "not written yet" and "the connection
dropped and the REQ has not been written again"; the state reads `Eosed` only
after the events that preceded that `EOSE` have been processed; an `EOSE` from
a dropped connection never makes it read `Eosed`; the value closes when the
`Req` is dropped or the relay shuts down.

## Goals / Non-Goals

**Goals:**

- One place holds a subscription's relay demand, and holding it is the demand.
- `Results::relays` and `Results::eose` are a pure function of the applied
  request, the route's current destinations and the held REQs' `ReqState`s.
- Relay stream items come from the same diff-against-current mechanism the
  event side already uses, and reach both stream readers and derived-value
  holders through one notifier.
- Add-before-release and release are properties of handle ordering, not of a
  timer or of a background task.

**Non-Goals:**

- Defining `ReqState`, its staleness rule, relay coverage, REQ combining or
  connection lifecycle. Those belong to `relay-req-current-state`.
- Any event-observation change: the accepted Watch, Publications input,
  `EventRecord` reduction and event reader queues belong to `one-event-level`.
- Any change to the `RelayStatus`, `RelayReply`, `Results` or `Item` types, or
  to how explicit relays and routing combine.
- Relay ranking, REQ resume-on-reconnect, subscription-cap handling.

## Decisions

### Decision 1: One `Held` value under the existing `CoreState` lock

`CoreState::network` is replaced by:

```
Held {
  request_number: u64,          // the applied request this demand was built for
  route: Option<Route>,          // the route demand, None when not routed
  reqs: BTreeMap<ReqKey, HeldReq>,
}
HeldReq { relay: RelayUrl, filters: Vec<Filter>, req: Req }
```

`Held` lives in `CoreState`, under the lock that already holds the applied
`request_number`, current-level state and readers. `HeldReq::filters` is the narrowed
filters the subscription asked - its own request datum, reported as
`RelayReply::filters` without recomputation, exactly as `wanted` does today.
Nothing else is stored: `req` is the handle, and its state is read from it.
The `Req` was taken from `RelayPool::relay_for(relay, options.account)`, so it
already carries the stable `(URL, required account)` connection identity.
`ReqKey` needs no account field because one `Core` has one immutable
`SubscribeOptions::account`; holder sharing already includes those options.

Rationale: the demand and the input are the same thing, so there is one door
for "what relay work this subscription has", and `initialized`, `number`,
`next_closed`, `OpenReq`, `ClosedReq` and `EoseState` - which exist only to
mirror owner facts - go with it. `Held::request_number` replaces
`initialized` and `NetworkState::number`, and stays under the same lock as
`CoreState::request_number` so the "has the network caught up" comparison and
the item diff are one atomic read.

`Held` is seeded at subscribe with `request_number: 1` when there is no relay
network or resolved relay work is disabled, and `0` otherwise, against
`CoreState::request_number: 1`. `run_network` is never spawned in either
relayless case. Such a subscription therefore reports no relay and
`eose == true` from the first read, including after `Subscriptions::shutdown`;
a relay-backed, relay-enabled one reports `eose == false` until its first
network pass. This preserves `relayless-subscription-opening` when that smaller
conformance change lands first and absorbs it when this change lands first.

Alternatives: keep `NetworkState` and only swap the reply path for a state
read - rejected, the mirrored maps are the defect, not the transport. Put
`Held` in a `Value` on `Core` instead of in `CoreState` - rejected: it splits
`request_number` across two locks, so the comparison and the diff would no
longer be atomic.

### Decision 2: A relay's status is the fold of its REQs' states

`Core::results` reads, under one lock, the current `Held` and one
`Level<ReqState>` per held `Req`, then folds per relay:

- `Closed(message)`: no REQ on that relay is open (every one reads `Closed`),
  and `message` is the last close message among them;
- `Eosed`: every open REQ on that relay reads `Eosed`;
- `WaitingRelay`: every open REQ on that relay reads `WaitingRelay`;
- `Asked`: otherwise.

`Results::eose` is `Held::request_number == CoreState::request_number` and
every relay `Eosed` or `Closed`. Levels are read once per fold so one REQ's
old state is never mixed with another's new state.

`relay_status` (`lib.rs:1545`) is rewritten to take `&[ReqState]`, keeping its
shape and its exhaustive-branch test; `EoseState` and `relay_is_eosed` are
deleted. While `Held::request_number` has not caught up with the applied
request, an `Eosed` or `Closed` REQ state answers the previous request and
folds as `Asked` (preserves the old `replies_current` gate), so a relay never reads settled for a request it has not run. `whole_subscription_eose` (`lib.rs:1568`) is unchanged.

Rationale: the aggregation rule is the subscription's own - it defines what a
*relay* status means for a subscription with several REQs there - while the
per-REQ facts are the relay's. Splitting exactly there removes the duplication
without putting a subscription concept in `relay-access`.

Alternative: ask the relay for a per-relay status - rejected. The relay does
not know which REQs belong to which subscription.

### Decision 3: Items come from `sync` diffing the last reported relay view

`CoreState` keeps `reported`, the relay view last handed to readers: the set of
relays with the filters asked on each, each relay's folded status, and each
held `ReqKey`'s closed message. `Core::sync` extends its existing per-change
item queueing to the relay side, comparing `reported` with the freshly folded
view:

- a relay in the new view and not in `reported`: one `Item::RelayAdded` with
  all its filters;
- a relay in `reported` and not in the new view: `Item::RelayRemoved`;
- a relay whose folded status becomes `Eosed` and was not: `Item::Eose`;
- each `ReqKey` whose state becomes closed and was not: `Item::Closed` with
  that message.

Added and removed are per relay, so two filters on one relay give one
`RelayAdded` carrying both and a relay whose filters change gives no item -
matching `relay_filters`' per-relay diff today (`lib.rs:2094-2108`). Closed is
per `ReqKey`, so two REQs closing on one relay give two items, matching
`Core::reply` firing per reply today. `reported` is then replaced with the new
view. `reported_closed`, the set of `ReqKey`s already reported closed and pruned
to the held set each sync, is the only other state kept, so a reacquired REQ
reports again. While `Held::request_number != CoreState::request_number`, `Closed` items are suppressed (and not recorded as reported) so they report once routing catches up. `add_reader` keeps backfilling from `Core::results` (`lib.rs:1372-1404`).

**Ordering**: `sync` SHALL read the `Req` levels before advancing the combined
event opening, and queue relay items after every event item produced by that
advance. The consumed contract guarantees a REQ reads `Eosed` only after its
preceding Events reached the accepted owner. Advancing the event level in the
same pass therefore puts those Events before `Item::Eose`. Reading levels only
after the event advance could observe a newly Eosed REQ whose final accepted
changes wait for the next pass.

Rationale: `sync` is already "bring results up to date and queue one item per
change". The one event level and relay view use the same diff-against-current
principle, and nothing reads `reported` to answer a query.

Alternative: per-reader revision cursors over the derived value - rejected: it
duplicates the diff per reader and makes item order depend on when each reader
last polled.

### Decision 4: One notifier wakes both reader kinds

Stream readers are woken by `ReaderState::push` inside `sync`; holders of the
derived `Live<Results>` are woken by an input signalling. `Core::replies` is
kept as that one input - renamed to `relay_view` - and `sync` bumps it
whenever the relay view changed, exactly as it is bumped today. `Core::connected`
and `Core::network_changed` are deleted.

Nothing in `fava-subscriptions` observes a `Req` to learn of a transition: the
network task waits on a change cursor over the held REQs' state values
(Decision 5) and calls `core.sync()`, which then does the diff, pushes items
and bumps `relay_view`. One place learns, one place diffs, one place notifies.

Alternative: put each `Req`'s state live value directly in `Core::inputs` so
the derived results wake on their own - rejected: it wakes the derived value
without running `sync`, so a stream reader would still see nothing, and the
input set would then have to be republished on every request change anyway.

### Decision 5: The network task only reconciles demand

`run_network` keeps its loop shape and loses its machinery. Each pass:

1. `core.sync()`, then read the applied request and its number under the lock;
2. compute `wanted` from the applied filters, the route's current destinations
   and `SubscribeOptions::on_relays` - unchanged from today, including that the
   fixed explicit set comes from the options captured at subscribe and never
   from a live value;
3. build the next `Held` by **moving** each `HeldReq` whose `ReqKey` is still
   wanted out of the current one, and taking a new `Req` for each new key from
   `RelayPool::relay_for(relay, core.options.account)`; reuse the route when the
   applied filters did not change;
4. install the next `Held` under the lock, then drop the previous one outside
   it, which releases only the `Req` handles that were not moved;
5. `core.sync()` again so the items for this transition are queued.

Then it waits on `stop`, `core.released`, the request's live-input changes, the
route's level changes, and a cursor derived over the held REQs' state values
(`Live::derived(held_states, || ()).changes()`), rebuilt each pass with the
held set. A wake on that last arm is the only thing a REQ state change needs.

No mpsc channel, no `next_token`, no `retry` or `deferred`, no
`handle_replies`, no `reply_token_matches`, no `Core::reply`, no abort handles,
and no abort loop at task exit.

Steps 3-4 are add-before-release with no window: every wanted REQ is held in
the new `Held` before the old one is dropped, and a REQ both requests want is
moved, never released and taken again - so an unchanged relay yields no
`RelayRemoved`/`RelayAdded` and the relay never sees a `CLOSE` for it.
`REQ_HANDOFF_GRACE` and its 20 ms sleep are deleted. `REQS_OPENED`, the test
counter, moves to the step-3 site where a new `Req` is taken.

### Decision 6: Release is the drop of `Held`, done by the last `Holder`

`Held` is in `CoreState`. The network task holds an `Arc<Core>` while it runs,
so `Core` does not drop with the last `Holder`. `Holder::drop` therefore
clears `held.route` and `held.reqs` itself, under the core lock, and drops them
there: release happens with the last holder and waits for no task. A network
pass that is mid-install sees `holder.strong_count() == 0` under that same lock
and drops what it built instead of installing it. The task keeps no `Route`
across its wait (a `Route`'s live view retains the routing registration), only
non-retaining change cursors; `core.released` only wakes it to stop looping.

### Decision 7: Take the REQ's statuses rather than ask for an extra bit

Folding `ReqState` changes two transient readings (proposal.md - What Changes):
a relay whose connection drops after EOSE reads `WaitingRelay` instead of
`Asked`, and a connected relay inside the 5 ms send debounce reads
`WaitingRelay` instead of `Asked`. Today's readings come from
`EoseState::ever` (`lib.rs:1540-1543`, set at `lib.rs:1489`) - a private
"this REQ has answered at least once" bit - and from passing
`connected == true` into `relay_status` before the REQ is on the wire.

Both new readings match the definitions in the spec better than today's: after
a drop the relay is not connected and the REQ is held until it reconnects, and
inside the debounce the REQ has not been sent on the open connection. The
delta updates the two status definitions and the `Connection drops after EOSE`
scenario to say so.

Alternative: have `relay-req-current-state` distinguish "answered before, not
written now" from "never answered" - rejected. It exists only to preserve a
reading that contradicts its own definition, nothing in fava or the examples
branches on it (`grep -rn "RelayStatus::" crates examples` reaches it only in
the explorer's status label and in tests), and it would put a second door on
`ReqState` for one caller. The finding is recorded here rather than handed to
that change.

## Risks / Trade-offs

- **Two statuses read differently in transient cases** - an app polling a
  relay's status during a reconnect or in the first 5 ms sees `WaitingRelay`
  where it saw `Asked`. Mitigation: the spec delta states both readings and
  their scenarios; no fava code branches on the difference, and the explorer
  only prints it. This is the one place the "unchanged observable values"
  invariant bends, and it is the decision to confirm before building.
- **The 20 ms handoff grace disappears, so a superseded relay subscription can
  be closed a few milliseconds earlier** - if the replacement REQ is not
  covered by the old one on that relay, the wire may show the old `CLOSE`
  before the new `REQ`, where today's overlap held it open across the relay's
  5 ms debounce. Mitigation: continuity at the wire is `relay-access`'s
  concern (coverage plus reference counting), and an uncovered REQ shares no
  events with the one it replaces; a task verifies the wire order against the
  relay fixture and that result is reviewed before the grace is deleted.
- **`reported` is state the subscription keeps about relays** - kept only to
  compute the change stream and never read to answer current results.
  Mitigation: `Core::results` reads `Held` and never `reported`, and a test
  asserts a read is correct with `reported` arbitrarily stale.
- **Folding on every read costs a `Level` read per held REQ** - a subscription
  on many relays pays that per `results()` call, where today it read
  pre-folded maps. Mitigation: `Live<Results>` memoizes until `relay_view` or
  another input signals, so repeated reads with no change fold once; the
  multiplexing benchmarks guard it.

## Migration Plan

One commit, no compatibility shim: the public types do not change, so there is
nothing for callers to migrate beyond the two transient status readings.
It cannot land before `relay-req-current-state`.

Rollback is reverting the commit; the removed machinery has no persisted state.
