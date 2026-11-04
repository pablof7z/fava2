# subscriptions

An app reads events by keeping a subscription: it subscribes with filters, chains the relays on
the builder, and reads `events` and `heard` as they change. `Fava::subscribe`, its builder and
`Subscription` are the `fava` module every showcase uses; `modules/subscriptions` holds the card a
`Subscription` is drawn as. A read whose authors change is a live `Filter`, shown in
[`feed`](../feed/README.md). The language is [`fava-repl`](../../README.md)'s.

```sh
RELAY=...   # the ordinary relay executable (docs/testing.md)
python3 examples/crates/e2e-support/live/run-supervised.py --profile ordinary --relay-bin "$RELAY" -- \
  tools/cargow run -p fava-repl -- -c /dev/null --var relay={relay} --var fallback={fallback} \
  --var cache=/tmp/subscribe.db < examples/fava-repl/showcase/subscriptions-subscribe/subscriptions-subscribe.fava
```

Without `<` a person types instead. The launcher (profile `ordinary`) starts local relays and
fills in their addresses, which `--var` gives the REPL: `$relay` (relay A here) and `$fallback`
(relay B). The scripts begin by building `$fava` over the SQLite file `$cache` as their event cache, so
they run with no init file (`-c /dev/null`).

## Keep a subscription

`only_on_relays` names the only relays a subscription asks and admits events from; a subscription
is a live `Fava::subscribe` read whose `events`, `event_count` and `heard` are current each time
you read them:

```text
$on_a = [$relay]
$on_b = [$fallback]
$sub = $fava.subscribe({ authors: $author, kinds: 1 }).only_on_relays($on_a).start()
wait!($sub.heard.eose == [$relay])     # relay A sent EOSE
wait!($sub.event_count == 1)          # backfill: one event held
$sub_b = $fava.subscribe({ authors: $author, kinds: 1 }).only_on_relays($on_b).start()
wait!($sub_b.heard.eose == [$fallback]) # the event was seen only on relay A
assert_eq!($sub_b.event_count, 0)
```

`heard` is what the subscription's relays said, per relay, as its callbacks heard it: `eose` lists
the relays that sent EOSE (a reconnect does not clear it), `closed` maps a relay to its `CLOSED`
message, `skipped` lists relays not asked, and `events_seen` counts the verified events seen, repeats
included; a forged, deleted or expired event is not counted. Each relay is its own entry: nothing rolls them into one
verdict. `wait!` evaluates its comparison again each time a live value it read
changes, and fails at the 30 second deadline showing the last value it found. Events read newest
first. There is no relay default: a relay is chained on each `$fava.subscribe(..)` and `$fava.publish($e)`, or routers choose it.

`subscribe(filters)` is Rust's `subscribe(..)` builder: `.accepted_staleness(seconds)` and
`.groupable(false)` set the same options, and `.start()` starts the subscription. `groupable(false)`
gives it a relay `REQ` of its own instead of sharing one with an equal subscription.

## Hold a subscription longer before it is written

A relay waits 5 ms after the first new subscription for others to join it before it writes the
REQ. `FavaRelayPools::builder(..).req_debounce(seconds)` sets that wait when the Fava is assembled,
and a builder without it is the 5 ms default. `seconds` may be fractional (`0.005` is 5 ms); `0` writes at
once and `60` holds every new REQ a minute, which is a way to watch the wait:

```
$fava = Fava::new(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder(WebSocketTransport::new()).req_debounce(60), [])
$sub = $fava.subscribe({ kinds: 1 }).only_on_relays([$relay]).start()
$sub.heard.eose
```

[`subscriptions-req-debounce`](../../showcase/subscriptions-req-debounce/) runs it with a 5 second wait.

## Many subscriptions, few REQs

Subscriptions with different and overlapping filters can be open at once; each reads only the
events its filter matches, and the relay is sent fewer REQs than there are subscriptions
(`$fava.relays().relays().snapshot().0.subscriptions` lists them, with their `holders`).
[`subscriptions-multiplexing`](../../showcase/subscriptions-multiplexing/) opens four, backfills and
pushes live events to them, and counts the REQs on the relay.

## Skip relays checked recently

`.accepted_staleness(seconds)` on the `subscribe` builder sets the age a check may have. A relay
whose REQ received EOSE and was then released (`close()`, or the filters moved) counts as checked
at that time for each replaceable event's `relay:kind:author`. A later subscription accepting a
check up to that many seconds old asks a relay only for the authors not checked there; without
`.accepted_staleness(..)` it asks always. A relay left with nothing to ask is listed in `heard.skipped`.
`requests()` and the card's relay rows show what was sent to which relay:

```text
$first = $fava.subscribe({ authors: $alice, kinds: 0 }).only_on_relays($on_a).start()
wait!($first.heard.eose == [$relay])
$first.close()                        # records the check on relay A
$covered = $fava.subscribe({ authors: $alice, kinds: 0 }).only_on_relays($on_a).accepted_staleness(3600).start()
assert_eq!($covered.requests().count, 0)      # no REQ; the card reads "no relay requests"
wait!($covered.heard.skipped == [$relay])   # no relay owes anything; events come from the cache
$mixed = $fava.subscribe({ authors: [$alice, $bob], kinds: 0 }).only_on_relays($on_a).accepted_staleness(3600).start()
assert_eq!($mixed.requests().0.filters.0.authors, [$bob])   # relay A is asked for Bob alone
```

A filter that names anything but replaceable or addressable kinds and authors is sent whole. The
check memory holds 100,000 keys by default; the REPL does not configure it. [`subscriptions-staleness`](../../showcase/subscriptions-staleness/)
runs this. The design is [`docs/specs/subscriptions.md`](../../../../docs/specs/subscriptions.md)
(A38 to A43).

## See it

At a terminal a bound `subscribe` line is a chip on the status bar, an EOSE glyph and the events
collected (`◐ ↓0`, then `● ↓5`); `/show $sub` expands it to a card: the badge, a row per relay with its
REQ's state and filters, and the events, live. A line that binds nothing drops the subscription
at once and says so (`dropped: assign it to keep it open`):

```text
$sub = $fava.subscribe({ kinds: 1, limit: 5 }).only_on_relays($on_a).start()
```

`c`, `s` and `d` on the card run `$sub.close()`, `$sub.stop()` and `drop($sub)`, and `drop` ends
the chip with a summary. [`fava-repl`](../../README.md) describes the widgets.

## End it

`$sub.close()` releases its relay REQs at once (a held `requests()` value reads empty) while events that reach the session another way still arrive; `$sub.stop()` also
stops delivery; `drop($sub)` ends it once nothing taken from it is still held:

```text
$held = $sub.requests()
$sub.close()                          # the REQ leaves relay A
assert_eq!($held, [])
$sub.stop()                           # later matching events no longer reach $sub
drop($sub)
```

[`subscriptions-subscribe`](../../showcase/subscriptions-subscribe/) covers the backfill of an event another client published earlier, a live
arrival pushed by the relay, EOSE, a subscription exclusive to relay B not admitting an event seen only
on relay A (the check follows `wait!`, so the relay had finished answering), a NIP-09 deletion
removing a held event, `close()`, `stop()`, `limit` as backfill only, and `drop`. Not covered:
NIP-40 expiry, and `ids` keeping a replaced event.

`cmd!("nak event ..")` puts an event on a relay through a client that shares no cache with the
session, so a read starts from data the session never saw. `nak` must be on `PATH`.
