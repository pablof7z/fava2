## Context

See proposal.md — Why. What matters for the approach:

- `Relay` already holds every fact the state needs, under one `Mutex<State>`:
  per relay subscription `pipeline: Option<_>` (`None` until the REQ is
  written), `eosed: bool`, `awaiting_auth`, and per connection `ready` and
  `attempt`. Each `Req` is a reader with `holds: BTreeSet<u64>` over the relay
  subscriptions covering its filters.
- The relay already recomputes, at each of those points, exactly the predicate
  this change needs: `holds.iter().all(|s| subscriptions[s].eosed)`. Today it
  uses that to send one `ReqItem::Eose` and to reset `eose_sent` on disconnect.
- `fava-live` gives the readable-value-plus-wake shape the repo already uses
  for `Relay::connected()` and `Relay::nip11()`: `Live<T>` is a current value
  (`snapshot`) plus a wake (`changes`), and `Value::replace` separates the swap
  from the notification so the wake can be dispatched after a lock is released.
- `WaitingRelay`, `Asked`, `Eosed` and `Closed` are the repo's settled
  vocabulary: `event-subscriptions` already defines them for a subscription's
  per-relay status, which `fava-subscriptions` reconstructs from `ReqItem`
  edges paired with `Relay::connected()` revisions.

## Goals / Non-Goals

**Goals:**

- One door on `Req` for what the relay answered, readable at any moment.
- The relay computes the state from what it already owns — no second bookkeeping
  path, no task, no timer, no polling.
- The state's vocabulary is the vocabulary the layer above already publishes.

**Non-Goals:**

- Changing how `fava-subscriptions` models, stores or publishes per-relay
  status; only how its per-REQ task learns of a transition.
- Changing REQ sharing, filter covering, the 5 ms pending deadline, connection
  demand, ingest-before-EOSE ordering, AUTH, `CLOSE` on release, or shutdown.
- Changing routing, `Events`, `Scope`, or the `event-subscriptions` spec.
- A per-relay-subscription state door. The state belongs to the `Req`, which is
  what a caller holds; relay subscriptions are an internal sharing detail.

## Decisions

### The state is `Live<ReqState>`, read from `Req::state()`

`Live<T>` is the repo's one mechanism for "current value plus wake", so a
consumer can read it, await its changes, and — because `fava-live` composes —
derive from it alongside the other live values it already holds.

Alternatives considered:

- A bespoke `Req::state() -> ReqState` snapshot plus `Req::changed().await`.
  Same two operations, a second mechanism for them, and it does not compose
  with `Live::map`/`zip`/`all`.
- A `tokio::sync::watch` handed out raw. Leaks the transport choice into the
  public API and bypasses `fava-live`'s closure semantics.

The value is owned by the `Req` and closes when the `Req` is dropped or the
relay shuts down. A `Req` made on a relay that has already shut down gets a
closed value — the same observable outcome as today's immediately-ended stream.

### `ReqItem` and the `Stream`/`next()` door are removed

Keeping both would leave two ways to learn one fact, and the edge door is the
lossy one: it is readable only by whoever watched from the start. The state
carries everything the edges carried — `Eose` is `Eosed`, `Closed(message)` is
`Closed(message)` — so the edge door is redundant, not complementary.

Alternative considered: keep the stream for existing callers and add the state.
Rejected — two doors for one job, and it would leave the reconstruction that
motivated this change in place as the supported path.

### Precedence when a `Req` holds several relay subscriptions

`Closed` > `WaitingRelay` > `Asked` > `Eosed`. `Closed` is terminal and cannot
be outvoted. Otherwise the weakest hold decides, which is the existing rule for
`EOSE`: a `Req` is only as far along as its least advanced relay subscription.
A `Req` always holds at least one relay subscription, including a REQ with no
filters, so there is no empty case.

### `WaitingRelay` means "not written on the relay's current open connection"

This covers three causes: the relay is not connected, the pending deadline has
not passed, and the connection dropped and the REQ has not been written again.
In all three cases nothing has been asked of the relay on a live connection.
The current canonical subscription status names only the first; the ordered
`subscription-demand-composition` delta expands it to all three when
subscriptions start reporting the REQ's state directly.

### After a connection drops, an `Eosed` REQ reads `WaitingRelay`, not `Asked`

On disconnect the relay clears `eosed` for every relay subscription and only
writes the REQs again once the new connection is ready. Between the drop and
that write, nothing has been asked, so `Asked` would be a false relay-level
report. Current subscriptions still reconstruct `Asked` from their copied
connection state. `subscription-demand-composition` deliberately replaces
that reconstruction and modifies their public status to `WaitingRelay` on the
drop, then `Asked` after the REQ is written again.

### Authentication keeps the connection identity and the REQ truth distinct

A relay is now one stable `(URL, required account)` connection identity. Every
REQ state belongs to that one relay; states from different required accounts
are never merged by this change.

An `auth-required:` `CLOSED` that fava successfully answers stays internal: the
relay subscription remains open with `awaiting_auth` set, is written again after
AUTH, and its REQ remains `Asked`. If the required-account policy declines,
names another account, or cannot sign, a REQ actually refused on that
connection instead becomes terminal `Closed(message)`, as canonical
`relay-access` requires.

### The state is computed under the relay's existing lock, notified outside it

Each reader gets a `Value<ReqState>`. At each point that already recomputes a
reader's EOSE predicate — attach, `EOSE` arrival, `CLOSED`, flush, connect,
disconnect, shutdown — the relay computes the reader's state and, when it
differs from the current one, calls `Value::replace` under the lock and
dispatches the returned notification after releasing it. `Reader::eose_sent`
disappears: it exists only to send the edge once, and "only on change" now
comes from comparing the computed state.

Alternative considered: derive the state lazily with `Live::derived` over
per-relay-subscription values. That would need a live value per relay
subscription and a derived value per reader per hold, for a predicate the relay
already evaluates in a few lines under one lock.

## Risks / Trade-offs

- **A live value coalesces, so `Eosed` immediately followed by `Closed` can be
  read only as `Closed`.** The relay-level fact is not lost — `Closed` is what
  is true — but a consumer that turns transitions into its own stream items can
  skip the `Eosed` one in that race. For `fava-subscriptions` this affects only
  the per-relay `Eose` item; its whole-subscription flag already counts a
  `Closed` relay as finished. → The spec states the coalescing explicitly, and
  the handoff below tells the subscriptions owner to treat `Closed` as implying
  its relay finished. Adding a second door, or a second field, to preserve an
  edge in that race would undo this change's point.
- **Every call site breaks at once.** → The migration is mechanical and the
  compiler finds every site; the affected files are listed in tasks.md.
- **Setting the state on every recomputation would wake readers needlessly.** →
  Replace only when the computed state differs from the current one.
- **Notifying while holding the relay's `Mutex<State>` would run reader wakes
  under that lock.** → Use `Value::replace` under the lock and `notify()` after
  it is released, as the relay already does for `connected`.

## Migration Plan

One change, no compatibility window: `ReqItem` is removed and `Req::state()`
added in the same commit as the call-site migration. The repo is the only
consumer. Rollback is reverting the change.

## Follow-on

`subscription-demand-composition` owns removing `fava-subscriptions`'
`eose_revision`/`connected.revision()` pairing and deriving relay results from
this state. It preserves the account captured by `SubscribeOptions` when it
acquires each account-scoped relay identity and treats a terminal `Closed` REQ
as having finished its stored events.
