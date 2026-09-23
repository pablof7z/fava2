## Why

A subscription runs the relay side of its own request. For every routed
`(relay, filter)` pair it spawns a forwarding task, holds a token, keeps a
`retry`/`deferred` queue for replies it could not apply, mirrors the relay's
connection level and EOSE revision into its own `open`/`closed` maps, and
sleeps 20 ms so a new REQ reaches the wire before the old one is aborted
(`crates/fava-subscriptions/src/lib.rs:1469-1537`, `1763-2177`). Every one of
those is a second copy of a fact the relay already owns, and each copy has its
own staleness rule. `relay-req-current-state` makes a REQ report its own
execution state, so none of it is needed: a subscription only has to hold
demand and read that state.

## What Changes

- A subscription's relay side becomes two kinds of held demand and nothing
  else: one `Route` for the applied request, and one `Req` per wanted
  `(relay, filter)` taken from the account-scoped relay identity selected by
  `SubscribeOptions::account`. Holding the handle is the demand; dropping it
  releases it.
- `Results::relays` and `Results::eose` are derived from the applied request,
  the route's current destinations and each held `Req`'s current state. A
  relay's `RelayStatus` is the fold of the states of the REQs the subscription
  holds on it.
- `Item::RelayAdded`, `Item::RelayRemoved`, `Item::Eose` and `Item::Closed`
  are queued from the change between the relay results last reported and the
  current ones - the same diff-against-current mechanism the event side
  already uses - instead of from forwarded relay replies.
- **REMOVED** subscription-owned relay machinery: the per-REQ forwarding task
  and its mpsc channel, the reply token, the `retry`/`deferred` reply queues
  and their re-application, `Core::reply`, the mirrored `NetworkState`
  (`open`, `closed`, `wanted`, `initialized`, `number`, `next_closed`,
  `OpenReq`, `ClosedReq`, `EoseState`), the copied connection levels
  (`Core::connected`, `Core::network_changed`), `relay_is_eosed`,
  `relay_filters`, the `eose_revision`-versus-connection-revision
  reconstruction, and the `REQ_HANDOFF_GRACE` sleep. `Core::replies` is kept
  in a narrower role: one counter, bumped when the relay view changed, that
  wakes holders of the derived results.
- Add-before-release becomes an ordering rule over held handles: the `Req`
  handles the new request wants are taken before the handles it no longer
  wants are dropped, with no timing window, and a REQ both requests want is
  kept rather than released and taken again.
- Relay-disabled subscriptions hold no route or REQ, start complete and spawn
  no relay task. This preserves or absorbs the smaller
  `relayless-subscription-opening` conformance fix.
- No change to the public relay-results types: `RelayStatus`, `RelayReply`,
  `Results` and the four relay `Item` variants keep today's shape. Event results
  remain the `EventRecord` values of the one public event level.

**BREAKING (observable, transient)** Two relay statuses change, because the
subscription now reports what the REQ reports instead of its own
reconstruction, and `relay-req-current-state` defines `WaitingRelay` as "the
REQ is not written on the relay's current open connection":

- a relay whose connection drops after it was Eosed reads **WaitingRelay**
  until its REQ is written again, where today it reads Asked;
- a relay that is connected but whose REQ is still inside the relay's 5 ms
  send debounce reads **WaitingRelay**, where today it reads Asked.

Both readings match the spec's own definition of the two statuses better than
today's do, and the distinction today's code draws exists only because the
subscription keeps a private "has this REQ ever answered" bit. Asking
`relay-req-current-state` to carry that bit was rejected: see design.md -
Decision 7.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `event-subscriptions`: a subscription's relay work is the demand it holds; a
  relay's status is the fold of its REQs' own reported states, with
  WaitingRelay and Asked redefined accordingly; relay stream items are the
  changes of the relay results; add-before-release and release are ordering
  rules over held handles rather than timed or task-driven.

## Impact

- `crates/fava-subscriptions`: `run_network`, `Core`, `CoreState`,
  `NetworkState` and `Core::results`. An estimated 400-500 lines of relay
  bookkeeping are deleted and replaced by derivation.
- No public API edit. `fava` re-exports `Item`, `RelayReply`, `RelayStatus`
  and `Results` unchanged (`crates/fava/src/lib.rs:24-25`).
- `examples/e2e/relay-query-routing-explorer` keeps compiling unchanged; its
  printed status for a relay can read `waiting-relay` where it read `asked`
  during the two transient cases above.
- Out of scope: event observation. `one-event-level` owns the accepted Watch,
  Publications input, `EventRecord` reduction and event reader queues. This
  change only derives relay demand, status and relay stream items beside that
  current event level.
- Depends on `relay-req-current-state` and cannot land before it. That change
  owns `ReqState`, its staleness rule and the removal of `ReqItem`; this
  change only reads the state.
- Preserves account-scoped read connections: different required accounts for
  one URL still acquire different relays and connections; the same account
  still shares one connection.
