# fava-subscriptions

Query, count, watch, and subscribe read one event level and return one
`EventRecord` shape. A retained observation gives the current matching records,
then each record that enters, changes, or leaves. Only subscribe asks relays;
watch retains the same observation with relay work disabled.

```rust,no_run
# use std::collections::BTreeSet;
# use fava::{Fava, Stores};
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_live::Value;
# use fava_publications_store_json::JsonPublicationStore;
# use nostr::prelude::{Filter, Kind};
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let event_cache: SqliteEventStore = SqliteEventStore::create("events.sqlite", Default::default())?;
# let fava = Fava::builder(Stores { event_cache, publication_store: JsonPublicationStore::new("publications") })
#     .build()?;
# let following = Value::new(BTreeSet::new()).live();
use fava_subscriptions::{Item, LiveFilter, Request};

let mut reactions = fava.subscribe(
    Request::new([LiveFilter::from(Filter::new().kind(Kind::Reaction)).authors(following)]),
)?;
while let Some(item) = reactions.next().await {
    match item {
        Item::Event(reaction) => {}          // one EventRecord from the shared level
        Item::Removed(id) => {}              // deleted, replaced, or no longer selected
        Item::RelayAdded { relay, filters } => {} // route addition and exact narrowed filters
        Item::RelayRemoved(relay) => {}      // route removal
        Item::Eose(relay) => {}              // that relay sent what it had
        Item::Closed { relay, message } => {}
    }
}
let results = reactions.live().snapshot(); // events, per-relay filters/status, aggregate EOSE, cache error
# Ok(())
# }
```

- Query, count, watch, and subscribe reduce the same level from accepted
  `Events` and every retained publication. Equal event ids coalesce, verified
  accepted bodies win malformed local copies, and sources are united.
- A publication contributes `Source::Local` immediately. Its Event may carry
  the all-zero signature while signing is pending; deletion, replacement,
  filtering, limits, and expiry apply through the same Nostr rules.
- Exclusive-relay reads ask only the exclusive set and consult no routers.
  They admit actual provenance or retained publication intent in the union of
  exclusive and on-relay sets. Bare local provenance does not qualify.
  Intent never adds relay provenance. Destination
  changes update matching results even when the event itself is unchanged.
- `ids`, `authors`, `kinds` and single-letter tags can be live sets. When one
  changes, the subscription yields the added matches and the removals. An
  empty live set matches nothing.
- `Request` describes only filters and event references. Fava's `Scope`
  supplies relay demand, router participation, accepted relay provenance, cache history,
  and required read-authentication account.
- Query and count read the current level without relay demand and then drop it.
  Watch consults no router and opens no relay request. Only subscribe retains
  the resolved route and relay demand.
- A subscribing task routes the request again when its filters change, opens
  the new REQs, then closes the ones no longer needed.
- Each relay entry carries the route's exact narrowed filters and a derived
  `Pending`, `Active`, or `Closed(message)` status and an `eosed` flag. The aggregate
  EOSE flag is true only after routing settles and every routed relay finishes.
- `flat_map(f)` keeps the set of values that current matches give.
- Dropping the subscription, and every value derived from it, closes its REQs
  and drops its route.

`Subscriptions::new(events, publications).with_relays(routing, pool)`
builds the owner; `Fava` does this. All four owner operations take the canonical
`ResolvedScope`; Scope derives demand and admission without copied option fields. See
[subscriptions](../../docs/specs/subscriptions.md).
