# fava-subscriptions

`fava-subscriptions` owns retained query state, the one query evaluator, relay-level compatible-filter grouping, and concrete read demand. It consumes the shared Routing engine directly.

## Subscribe to text notes from one explicit relay

```rust,ignore
let subscriptions = Subscriptions::with_accounts_and_relays(
    events,
    accounts,
    relays,
);
let notes = subscriptions.subscribe(
    Query::only_from([Filter::new().kind(Kind::TextNote)], [relay])
)?;

let current = notes.snapshot();
let mut live = notes.live();
let changed = live.changed().await;
```

The owner itself converts its selected concrete read set into retained `RelayRead` handles. It reads only their public snapshots and releases them when the last semantic contributor disappears. Relay-author predicates retain `RelayDocumentRead` handles and qualify already accepted raw events from the document's public `self_key`; an explicit document refresh reevaluates those results. Relays never receives Subscriptions or a callback that scans its demand.

Signals are wake-only: callers reread the complete current level after `changed()`. `accepted().values()` is the single typed result path; accepted-event associations carry factual records and occurrences. The existing `pending()` slice remains separately observable and never enters typed callbacks or router inputs. Subscriptions does not accept events, persist publications, open sockets itself, or interpret transport internals.

Built-in discovery routers keep only weak Subscriptions access and use the
accepted-only fixed-source support entry point. Their support shares evaluator
nodes with equivalent app queries, excludes pending Publications, and cannot
recursively request routed sources.
