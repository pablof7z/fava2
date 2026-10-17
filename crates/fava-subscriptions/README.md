# fava-subscriptions

Owns routing and relay demand for an observation's live filters. It watches filters and route
changes, acquires the required relay REQs, replaces them when necessary, and releases them when
the last demand handle drops. Event matching and result membership belong to `fava-observations`.

`Subscriptions::new(routing, relay_for)` receives the existing Routing owner and an assembly-owned
relay factory. `subscribe(filters, scope)` accepts `Live<Vec<Filter>>` and returns a handle whose
`demands()` exposes each relay, its requested filters and its progress. Each relay owns its REQ
sharing and connection work. Replacements acquire the new REQs before releasing the old ones.

```rust
use std::sync::Arc;
use fava_live::Value;
use fava_relay::Relay;
use fava_routing::Routing;
use fava_scope::{ResolvedScope, Scope, Sources};
use fava_subscriptions::Subscriptions;
use nostr::prelude::{Filter, Kind, PublicKey, RelayUrl};
# fn example(relay_for: Arc<dyn Fn(&RelayUrl, Option<PublicKey>) -> Relay + Send + Sync>) {
let subscriptions = Subscriptions::new(Routing::new(), relay_for);
let filters = Value::new(vec![Filter::new().kind(Kind::TextNote)]);
let local = ResolvedScope::from(Scope {
    sources: Sources { relays: Some(false), ..Default::default() },
    ..Default::default()
});
let demand = subscriptions.subscribe(filters.live(), local);
assert!(demand.demands().snapshot().is_empty());
# }
```

Local-only demand creates neither a relay nor a background task. Relay-enabled demand uses Tokio.
Retaining a `demands()` live value keeps its demand handle alive; retaining a demand's progress
keeps that particular relay REQ alive.
