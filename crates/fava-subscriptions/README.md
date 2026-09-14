# fava-subscriptions

Subscriptions over the event cache. A subscription gives the matching events
fava has, then each event that starts or stops matching, and keeps the right
relays asked.

```rust,ignore
use fava_subscriptions::{Item, LiveFilter, Request};

let mut reactions = fava.subscribe(
    Request::new([LiveFilter::from(Filter::new().kind(Kind::Reaction)).authors(following)]),
)?;
while let Some(item) = reactions.next().await {
    match item {
        Item::Event(reaction) => {}          // signed, or the app's unsigned publication
        Item::Removed(id) => {}              // deleted, replaced, or no longer selected
        Item::RelayAdded { relay, filters } => {} // route addition and exact narrowed filters
        Item::RelayRemoved(relay) => {}      // route removal
        Item::Eose(relay) => {}              // that relay sent what it had
        Item::Closed { relay, message } => {}
    }
}
let results = reactions.live().snapshot(); // events, per-relay filters/status, aggregate EOSE, cache error
```

- Results come from a cache watch plus `Publications::unsigned()`. Relays only
  bring events into the cache.
- `ids`, `authors`, `kinds` and single-letter tags can be live sets. When one
  changes, the subscription yields the added matches and the removals. An
  empty live set matches nothing.
- `Request::from(relays)` adds relays to the route. `Request::only_from(relays)`
  asks only those relays and no router. Neither decides which cached events
  match.
- One task per subscription routes the request again when its filters change,
  opens the new REQs, then closes the ones no longer needed.
- Each relay entry carries the route's exact narrowed filters and a derived
  `WaitingRelay`, `Asked`, `Eosed`, or `Closed(message)` status. The aggregate
  EOSE flag is true only after routing settles and every routed relay finishes.
- A filter with NIP-50 search text is refused with `SubscribeError::Search`.
- `flat_map(f)` keeps the set of values that current matches give.
- Dropping the subscription, and every value derived from it, closes its REQs
  and drops its route.

`Subscriptions::new(events).with_relays(routing, pool).with_unsigned(unsigned)`
builds the owner; `Fava` does this. See
[subscriptions](../../docs/architecture/subscriptions.md).
