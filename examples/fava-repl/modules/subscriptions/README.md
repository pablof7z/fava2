# subscriptions

An app reads events by keeping a subscription: it subscribes with filters, chains the relays on
the builder, and reads `events` and `heard` as they change. `Fava::subscribe`, its builder and
`Subscription` are the `fava` module every showcase uses; `modules/subscriptions` holds the REPL's
own `subscriptions::query`, a read whose authors change. The language is
[`fava-repl`](../../README.md)'s.

```sh
export FAVA_E2E_ORDINARY_RELAY_BIN=...   # the ordinary relay executable (docs/testing.md)
FAVA_E2E_PROFILE=ordinary python3 examples/crates/e2e-support/live/run-supervised.py -- \
  tools/cargow run -p fava-repl < examples/fava-repl/modules/subscriptions/scripts/subscribe.txt
```

Without `<` a person types instead. The launcher (profile `ordinary`) starts local relays and
gives their addresses to the REPL: `$env.FAVA_E2E_RELAY_URL` (relay A here) and
`_FALLBACK_URL` (relay B). The same line replays `query.txt`, which needs `--routers fallback`
(its `query(..)` reads the follows through the fallback router). The tests run both with
`--event-cache <file>`, a SQLite cache.

## Keep a subscription

`only_on_relays` names the only relays a subscription asks and admits events from; a subscription
is a live `Fava::subscribe` read whose `events`, `event_count` and `heard` are current each time
you read them:

```text
$on_a = [$env.FAVA_E2E_RELAY_URL]
$on_b = [$env.FAVA_E2E_FALLBACK_URL]
$sub = $fava.subscribe({"authors": [$author], "kinds": [1]}).only_on_relays($on_a).start()
wait!($sub.heard.eose == [$env.FAVA_E2E_RELAY_URL])     # relay A sent EOSE
wait!($sub.event_count == 1)          # backfill: one event held
$sub_b = $fava.subscribe({"authors": [$author], "kinds": [1]}).only_on_relays($on_b).start()
wait!($sub_b.heard.eose == [$env.FAVA_E2E_FALLBACK_URL]) # the event was seen only on relay A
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

## Skip relays checked recently

`.accepted_staleness(seconds)` on the `subscribe` builder sets the age a check may have. A relay
whose REQ received EOSE and was then released (`close()`, or the filters moved) counts as checked
at that time for each replaceable event's `relay:kind:author`. A later subscription accepting a
check up to that many seconds old asks a relay only for the authors not checked there; without
`.accepted_staleness(..)` it asks always. A relay left with nothing to ask is listed in `heard.skipped`.
`requests()` and the card's relay rows show what was sent to which relay:

```text
$first = $fava.subscribe({"authors": [$alice], "kinds": [0]}).only_on_relays($on_a).start()
wait!($first.heard.eose == [$env.FAVA_E2E_RELAY_URL])
$first.close()                        # records the check on relay A
$covered = $fava.subscribe({"authors": [$alice], "kinds": [0]}).only_on_relays($on_a).accepted_staleness(3600).start()
assert_eq!($covered.requests().count, 0)      # no REQ; the card reads "no relay requests"
wait!($covered.heard.skipped == [$env.FAVA_E2E_RELAY_URL])   # no relay owes anything; events come from the cache
$mixed = $fava.subscribe({"authors": [$alice, $bob], "kinds": [0]}).only_on_relays($on_a).accepted_staleness(3600).start()
assert_eq!($mixed.requests().0.filters.0.authors, [$bob])   # relay A is asked for Bob alone
```

A filter that names anything but replaceable or addressable kinds and authors is sent whole. The
check memory holds 100,000 keys by default; the REPL does not configure it. `scripts/staleness.txt`
runs this. The design is [`docs/specs/subscriptions.md`](../../../../docs/specs/subscriptions.md)
(A38 to A43).

## See it

At a terminal a bound `subscribe` line is a chip on the status bar, an EOSE glyph and the events
collected (`◐ ↓0`, then `● ↓5`); `/show $sub` expands it to a card: the badge, a row per relay with its
REQ's state and filters, and the events, live. A line that binds nothing drops the subscription
at once and says so (`dropped: assign it to keep it open`):

```text
$sub = $fava.subscribe({"kinds": [1], "limit": 5}).only_on_relays($on_a).start()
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

`scripts/subscribe.txt` covers the backfill of an event another client published earlier, a live
arrival pushed by the relay, EOSE, a subscription exclusive to relay B not admitting an event seen only
on relay A (the check follows `wait!`, so the relay had finished answering), a NIP-09 deletion
removing a held event, `close()`, `stop()`, `limit` as backfill only, and `drop`. Not covered:
NIP-40 expiry, and `ids` keeping a replaced event.

## A read whose authors change

`scripts/query.txt` signs a note, reads it back from the relay alone, then keeps one query whose
authors are a fixed key, a key the script changes, and the keys a viewer's kind-3 follow list
names. A replacing follow list retracts one author's note and admits another's:

```text
$echo = $fava.subscribe({"ids": [$hello.id]}).only_on_relays([$relay]).start()
wait!($echo.heard.eose == [$relay])
assert_eq!(occurrences($hello.id), [$relay])
$q = query($relay, $direct, $direct, $viewer)
wait!($q.event_count == 2)            # $viewer follows $old: $direct's note and $old's
$fava.publish($new_list).with_session($viewer_signer).only_on_relays([$relay]).start()   # replaces the follow list
wait!($q.events.0.id == $new_note.id)
$q.set_author($old)                   # the settable key
wait!($q.event_count == 3)
```

`query` is the REPL's, not fava's: an app writes it today as one `Live` set built from three
branches, which no REPL line can write:

```rust
let followed = follows(&fava, viewer);                   // no relay named: routing decides
let author = Value::new(live_author);                    // query(..).set_author sets it
let authors = Live::fixed(BTreeSet::from([direct]))
    .zip(&author.live())
    .zip(&followed)
    .map(|(chosen, followed)| { /* fixed ∪ live ∪ followed */ });
let (subscription, events, _heard) = collect_events(
    fava.subscribe(Filter::new().kinds(Kind::TEXT_NOTE).authors(authors)).only_on_relays([relay]),
);
```

`fixture::occurrences` is the relays the session's cache saw an event on; an empty list does not
exclude an event. `fixture::seed` puts an event on a
relay through a second `Fava` that shares no cache with the session, so a read starts from data
the session never saw.
