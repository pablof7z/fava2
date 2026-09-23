# Resource demand and ownership

A consumer holds what it needs. The owner of that thing decides how to provide
it. Holding or observing a relay is not connection demand; an explicit
connection or a REQ, notice stream, unsettled COUNT, or send made from it is.
A subscription holds one REQ per routed relay and filter; it never opens or
closes a socket. A publication holds a send; it does not own a connection.

The pool identifies read relays by `(URL, required account)`: equal pairs
share one connection, while different accounts and `None` versus an account
do not. Its construction closure receives only the URL, and the pool applies
the required account afterward. A required-account relay authenticates Main
only as that account; without one, a pending sender still provides ordinary
send-only AUTH.

This extends the [owner rules](README.md) to relays and connections.

## Who owns what

| Responsibility | Crate | Owns |
| --- | --- | --- |
| Relay choice | `fava-routing` and the app's routers | The relays, and for reads the filters, picked for each request |
| Subscriptions | `fava-subscriptions` | Each subscription's request, results, cache watch, route and REQs |
| Publications | `fava-publications` | Durable intentions, event ids, deliveries, and the sends it holds |
| Relay pool | `fava-relay-pools` | One retained relay per `(URL, required account)` pair |
| One relay | `fava-relay` | Its connection, shared REQs, sends, counts, AUTH and NIP-11 document |
| Accepted events | `fava-events` and its store | Accepted event truth and the watches on it |
| Transport | `fava-transport-websocket` | Socket I/O and the NIP-11 HTTP fetch |
| Assembly | `fava` | Wiring the owners together; no policy of its own |

```text
fava-subscriptions        fava-publications        Outbox router
REQ per (relay, filter)   send per destination     REQ per indexer
          \                      |                      /
           +---- fava-relay-pools: relay(url, read account) ----+
                                 |
             fava-relay: one Relay per pair, connected while demanded
                                 |
                     fava-transport-websocket
```

The arrows show who holds what, not a call stack. The WebSocket adapter
implements the `Transport` contract that `fava-relay` defines, and depends on
it.

## What holding means

- A `Relay` handle or observation creates no connection demand. A
  `RelayConnection`, `Req`, `Notices` stream, or a `count` or `send` future
  that has not settled does.
- The pool keeps a strong stable relay per `(URL, required account)` pair.
  When the last connection demand ends, that relay's connection closes while
  its identity and observations remain. There is no idle timer.
- Dropping a `Req` removes its reader. The REQ on the wire is closed when it
  has no readers left.
- Dropping a send's future stops the send.
- Holding a relay's NIP-11 document holds no connection.

Holding is state, not a count of messages. Adding a holder may need no new
work: a REQ with the same filters joins the one already open. Dropping one
holder does not disturb the others.

## Example: one request, two routed fragments

An app subscribes to `kinds: [0], authors: [alice, bob]`. Routing picks:

| Relay | Filter |
| --- | --- |
| relay1 | `kinds: [0], authors: [alice]` |
| relay2 | `kinds: [0], authors: [bob]` |

The subscription holds `relay1.req([alice's filter])` and
`relay2.req([bob's filter])`. Reducing the route to `{relay1, relay2}` would
lose the filters and could send the whole Alice-and-Bob filter to both relays.

A second subscription asks relay1 for Alice's filter too. Its REQ joins the
open one on the wire. It first gets the events relay1 already sent, from the
cache.

When the first subscription is dropped, its Bob REQ closes, and relay2's
connection closes if nothing else holds relay2. The Alice REQ on relay1 stays
for the second subscription.

Relays store each event in the cache before passing it on. Subscriptions see
events through their cache watches. Neither a REQ nor the pool owns events. An
`EOSE` ends the stored part of a REQ, not the subscription's demand.

## Example: offline, partial discovery, then online

`F0[A]` means `{kinds: [0], authors: [alice]}`. `I` is an indexer and `F` a
fallback relay. The routers are `Outbox([I])` then `Fallback([F])`. Alice has a
cached relay list naming R1. Bob has none.

```text
app: subscribe F0[A,B]
  subscription reads the cache -> cached kind-0 events reach the app at once
  Routing pass, from memory:
    Outbox: Alice's cached list -> R1:F0[A], covers A; Bob unknown
    Fallback: Bob uncovered -> F:F0[B], covers B
  Outbox holds I.req(F10002[B])
  subscription holds R1.req(F0[A]) and F.req(F0[B])
  each relay starts connecting at once; failed attempts retry

network returns -> each relay connects and writes its REQs
I: EOSE, no list for Bob -> route unchanged; F already covers Bob

later I sends Bob's relay list naming R2 (the lookup REQ stays open)
  I stores it -> Outbox's cache watch wakes -> Routing pass adds R2:F0[B]
  route: R1:F0[A], F:F0[B], R2:F0[B]   (a route only grows while held)
  subscription opens R2.req(F0[B])

app drops the subscription -> its REQs and route drop -> Outbox's I REQ drops
  -> each connection closes if nothing else holds its relay
```

Fallback covers Bob at once, offline or not. It does not wait for the indexer.
When Outbox later covers Bob, the route adds R2 and keeps F. [Routing](routing.md)
describes the ordered pass.

## Example: a growing request

Alice's liked set goes from `{A, B}` to `{A, B, C}`. A subscription with
`ids` from that set opens a REQ for `ids: [A, B, C]` on relay R, then drops its
REQ for `ids: [A, B]`.

On R, the open relay subscription for `ids: [A, B]` covers A and B. The new
REQ references it and asks only for C with a new relay subscription. R sends C
and `EOSE`; the new REQ's state reads `Eosed` only after the `ids: [A, B]`
relay subscription has also sent `EOSE`. The relay subscription for
`ids: [A, B]` stays open until the first REQ is dropped. See
[relays](relays.md#sharing-reqs).

## Example: a publication to relay A

Publications records the intention and its destination durably. After Events
accepts the signed event, Publications calls `pool.relay(A).send(event)` and
holds the future. The relay writes the EVENT when connected. It writes it again
after a dropped connection or when no answer comes in time. The send settles
only on A's `OK`. Publications records `Accepted` or `Refused` and drops the
future. If nothing else holds A, its connection closes.

Dropping the app's `Publication` handle does not cancel the intention. After a
restart, deliveries still waiting are sent again once the pool is installed.

## Signals and effects

- An owner commits its state before it tells anyone. A signal means "read
  again"; it carries no instruction.
- Wakes, callbacks and destructors run outside the owner's lock.
- An effect's result returns as input to the owner that started it. A late
  answer for work already dropped changes nothing. A relay ignores an `OK` for
  a send it no longer holds, and a subscription ignores items from a REQ it
  closed.

## Shutdown

Every owner has one shutdown verb:
`shutdown(&self) -> impl Future<Output = ()> + Send + 'static`. Calling it
stops new work at once. Awaiting it proves the owner's tasks have finished.
`fava.shutdown()` does this for subscriptions, publications, the relay pool,
routing, accounts and events together. Final values stay readable after
shutdown.

## What the tests show

1. Holding a relay alone does not connect it. A REQ made from it does; ending
   the last connection demand closes the connection. Every request for the
   same `(URL, required account)` pair shares one connection, while different
   accounts do not.
2. REQs with the same filters share one REQ on the wire. A late joiner gets
   what the relay already sent, then `EOSE`.
3. A growing REQ asks only for the added values. Fifty one-author additions
   leave at most one REQ per filter shape after `EOSE`.
4. A subscription opens a REQ on a newly routed relay before it closes the REQs
   the new route no longer uses. Dropping it closes its REQs.
5. A send settles only on the relay's `OK`, and writes the event again after a
   drop or when no answer comes.
6. Cached results reach the app without waiting for routing or the network.
7. Awaiting shutdown proves tasks finished while final values stay readable.

The [issue inventory](issues/README.md) and the
[implementation plan](resource-demand-plan.md) record the design before
streaming subscriptions.
