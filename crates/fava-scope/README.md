# fava-scope

Owns partial and resolved operation context: account selection, whether relay work is enabled,
additive relay destinations and an optional exclusive relay set. It holds no accounts, routing
or event state. Every read uses the configured event cache; there is no cache bypass switch.

`Scope` is partial. An omitted field inherits its outer value. `Update::set(None)` clears an
account override or exclusive relay set; `Update::Inherit` preserves it. `ResolvedScope` applies
these updates and exposes the complete context used by other owners.

```rust
use fava_primitives::RelayUrl;
use fava_scope::{ResolvedScope, Scope, Sources, Update};

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let context = ResolvedScope::from(Scope {
    sources: Sources {
        exclusive_relays: Update::set(Some([relay.clone()].into())),
        ..Default::default()
    },
    ..Default::default()
});
assert_eq!(context.work_relays(), &[relay].into());
assert!(!context.uses_routers());
```

`on_relays` adds destinations to routers. An `exclusive_relays` set replaces network destinations
and suppresses routers. Read admission is unrestricted without exclusivity; with exclusivity,
an event qualifies once a relay in either the exclusive or additive set accepts it or returns it
on a REQ. A publication awaiting its first qualifying relay remains outside that selection.

`use_relays: false` prevents REQs and publishing delivery; it does not hide events already known
locally. Publishing with relay work disabled fails rather than creating an undeliverable intent.
An empty exclusive set suppresses routing and creates no relay work. Defaults use relay work,
no account override, no additive destinations and no exclusive set.
