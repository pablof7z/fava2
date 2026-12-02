# fava

REPL binding of [`fava`](../../../../crates/fava/README.md): `Fava`, the builders of its operations
(`subscribe`, `publish`, `query`) and `Subscription`. Every showcase uses it. The Rust `Subscription`
delivers changes to callbacks (`on_change`, `on_eose`, ...); the REPL has no closures, so `.start()`
attaches a collector and the `Subscription` it returns holds what the callbacks would have been
given:

| REPL | Rust callback it collects |
| --- | --- |
| `$sub.events`, `$sub.event_count` | `on_change`: the events held, newest first |
| `$sub.heard.eose` | `on_eose`: relays that sent EOSE (a reconnect does not clear it) |
| `$sub.heard.closed` | `on_closed`: relay to its `CLOSED` message |
| `$sub.heard.skipped` | `on_skipped`: relays not asked because a recent check covers them |
| `$sub.heard.events_seen` | `on_event_seen`: verified events seen, repeats included |
| `$sub.requests()` | `Subscription::requests`: the relay demand, one row per relay |

`wait!($sub.event_count == 1)` re-evaluates each time a live value it read changes and fails at a
30 second deadline, showing the last value it found. A `Subscription` is drawn as a card
([`subscription_card.rs`](subscription_card.rs)). Scripts that use it:
[`subscriptions-subscribe`](../../showcase/subscriptions-subscribe/),
[`subscriptions-multiplexing`](../../showcase/subscriptions-multiplexing/),
[`subscriptions-req-debounce`](../../showcase/subscriptions-req-debounce/),
[`subscriptions-staleness`](../../showcase/subscriptions-staleness/),
[`feed-composition`](../../showcase/feed-composition/) and
[`feed-lists`](../../showcase/feed-lists/).

## Keep a subscription

An app reads events by keeping a subscription: it subscribes with filters, chains the relays on the
builder and reads what arrives. `only_on_relays` names the only relays a subscription asks and
admits events from. There is no relay default: a relay is chained on each `subscribe` and
`publish`, or routers choose it ([`fava_router_outbox`](../fava_router_outbox/README.md)).

```text
$sub = $fava.subscribe({ authors: $author, kinds: 1 }).only_on_relays([$relay]).start()
wait!($sub.heard.eose == [$relay])     # relay A sent EOSE
wait!($sub.event_count == 1)           # backfill: one event held
$sub_b = $fava.subscribe({ authors: $author, kinds: 1 }).only_on_relays([$fallback]).start()
wait!($sub_b.heard.eose == [$fallback])
assert_eq!($sub_b.event_count, 0)      # the event was seen only on relay A
```

```rust,ignore
let filter = Filter::new().kinds(KIND_TEXT_NOTE).authors(author);
let subscription = fava
    .subscribe(&filter)                  // #[must_use]: nothing happens yet
    .only_on_relays([relay])
    .on_change(|change| {
        for event in &change.added_or_updated {
            println!("{}: {}", event.id, event.content);
        }
    })
    .on_eose(|sub, relay| println!("{relay} sent everything it had"))
    .start();
```

At a terminal a bound `subscribe` line is a chip on the status bar, an EOSE glyph and the events
collected (`◐ ↓0`, then `● ↓5`); `/expand $sub` expands it to a card: the badge, a row per relay with
its REQ's state and filters, and the events, live. A line that binds nothing drops the subscription
at once and says so (`dropped: assign it to keep it open`). `c`, `s` and `d` on the card run
`$sub.close()`, `$sub.stop()` and `drop($sub)`.

## End it

`close()` releases the subscription's relay REQs at once while events that reach the session another
way still arrive; `stop()` also stops delivery; `drop($sub)` ends it once nothing taken from it is
still held.

```text
$held = $sub.requests()
$sub.close()                           # the REQ leaves relay A
assert_eq!($held, [])
$sub.stop()                            # later matching events no longer reach $sub
drop($sub)
```

```rust,ignore
subscription.close();                  // the relay REQs close; requests() reads empty
subscription.stop();                   // and on_change is given no further change
```

## Many subscriptions, few REQs

Subscriptions with different and overlapping filters can be open at once. Each reads only the events
its filter matches, and a relay is sent fewer REQs than there are subscriptions: an open REQ that
covers a new subscription is shared instead of a second being sent. A relay waits 5 ms after the
first new subscription for others to join before it writes the REQ.
`FavaRelayPools::builder(..).req_debounce(..)` sets that wait once, when the `Fava` is assembled.
`groupable(false)` on a subscription gives it a REQ of its own.

`.close_on_eose()` on a subscription ends each relay's REQ at that relay's EOSE: `requests()` loses
that relay while slower ones stay, and the subscription stays open until `.stop()`. A REQ another
subscription shares stays on the wire for it.

```text
$fava = Fava::builder(MemoryPublicationStore::new(), $event_cache, FavaRelayPools::builder(WebSocketTransport::new()).req_debounce(60)).build()
$sub = $fava.subscribe({ kinds: 1 }).only_on_relays([$relay]).start()
$fava.pool().relays().snapshot().0.subscriptions        # the REQs on the wire, with their holders
```

```rust,ignore
let pool = FavaRelayPools::builder(transport).req_debounce(Duration::from_secs(60));
let fava = Fava::builder(store, cache, pool).routers(routers).build()?;
```

[`subscriptions-multiplexing`](../../showcase/subscriptions-multiplexing/) opens four overlapping
subscriptions and counts three REQs on the relay;
[`relays-traffic-folding`](../../showcase/relays-traffic-folding/) shows the frames.
[`subscriptions-close-on-eose`](../../showcase/subscriptions-close-on-eose/) shows `.close_on_eose()`'s `CLOSE` per relay in the traffic cards.

## Skip relays checked recently

`.accepted_staleness(seconds)` sets the age a check may have. A relay whose REQ received EOSE and
was then released counts as checked at that time for each replaceable event's
`relay:kind:author`. A later subscription that accepts a check that old asks that relay only for the
authors not checked there; a relay left with nothing to ask is listed in `heard.skipped`. Without
`.accepted_staleness(..)` it always asks.

```text
$first = $fava.subscribe({ authors: $alice, kinds: 0 }).only_on_relays([$relay]).start()
wait!($first.heard.eose == [$relay])
$first.close()                         # records the check on relay A
$covered = $fava.subscribe({ authors: $alice, kinds: 0 }).only_on_relays([$relay]).accepted_staleness(3600).start()
assert_eq!($covered.requests().count, 0)
wait!($covered.heard.skipped == [$relay])
```

```rust,ignore
let covered = fava
    .subscribe(&Filter::new().kinds(KIND_METADATA).authors(alice))
    .only_on_relays([relay])
    .accepted_staleness(std::time::Duration::from_secs(3600))
    .start();
```

## Compose queries

A filter field takes more than a value: a `Live`, a query, or a list mixing them (the field is
their union). `.without(..)` and `.intersect(..)` take the same lists.
`flat_map` turns the events a subscription selects into a set of values for another filter field.
Rust passes a function; the REPL names one, because it has no closures: `public_keys` gives keys
(`authors`, `#p`), `event_ids` event ids (`ids`, `#e`), `identifier` the `d` value (`#d`), `ids` the
events' own ids, `authors` their authors, and `followed_keys` a contact list's keys
([`fava_follows`](../fava_follows/)). `.sorted(By::Count)` (or `By::Newest`, `By::Oldest`) before
`.start()` orders the values, each entry `{ value, events, newest, oldest }`; `.set` on the started
query is the values alone.

```text
$lists = $fava.subscribe({ kinds: 3, authors: $fava.current_pubkey() })
$following = $lists.flat_map(public_keys)
$notes = $fava.subscribe({ kinds: 1, authors: $following }).only_on_relays([$relay]).start()

$follows = $fava.subscribe({ kinds: 3, authors: $fava.current_pubkey() }).only_on_relays([$relay]).flat_map(public_keys)
$mutes = $fava.subscribe({ kinds: 10000, authors: $fava.current_pubkey() }).only_on_relays([$relay]).flat_map(public_keys)
$notes = $fava.subscribe({ kinds: 1, authors: [$pablo, $follows.without($mutes)] }).only_on_relays([$relay]).start()
```

```rust,ignore
let notes = fava
    .subscribe(Filter::new().kinds(KIND_TEXT_NOTE).authors(
        fava.subscribe(Filter::new().kinds(KIND_CONTACT_LIST).authors(fava.current_pubkey()))
            .flat_map(public_keys),
    ))
    .only_on_relays([relay])
    .start();

let reposted = fava
    .subscribe(Filter::new().kinds(6).authors(follows(&fava, me)))
    .flat_map(event_ids)
    .sorted(By::Count)
    .start();
let feed = fava.subscribe(Filter::new().kinds(KIND_TEXT_NOTE).ids(reposted.set())).start();
```

A started query bound to a variable at a terminal gets a chip (`● {12}`: its relay requests'
EOSE, then how many values) and a card listing the values, sorted ones with how many events name
each ([`value_subscription_card.rs`](value_subscription_card.rs)); dropping the variable closes
the query and ends the card. `TagMapWidget::new($tags)`, a REPL type
([`tag_map.rs`](tag_map.rs)), takes an unstarted query of hashtags, starts it sorted by
`By::Count`, and draws the ranking as bars, each hashtag with how many follows list it
([`feed-hashtags`](../../showcase/feed-hashtags/)). A query left unstarted runs in every operation
that reads it: `TagMapWidget::new($tags)` and a feed with `"#t": $tags` each start it, and the relay
shares the REQs, so each goes on the wire once with two holders.

Queries nest. The groups whose administrators (kind 39001 `p` rows) the user follows, read through
their `d` rows as kind 39000 metadata:

```text
$admins = $fava.subscribe({ kinds: 39001, "#p": $fava.follows($fava.current_pubkey()) }).only_on_relays([$relay])
$group_ids = $admins.flat_map(identifier)
$groups = $fava.subscribe({ kinds: 39000, "#d": $group_ids }).only_on_relays([$relay]).start()
```

Following another administrator adds that group to `$groups`. Logging in as someone else changes
the inner filter, which moves the set, which refilters the outer.
