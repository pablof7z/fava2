# fava-scope

Owns partial and resolved operation context: account selection, whether relay work is enabled,
additive relay destinations and an optional exclusive relay set. It holds no accounts, routing
or event state. Every read uses the configured event cache; there is no cache bypass switch.

`Scope` is partial and built with `with_account`, `with_use_relays`, `with_on_relays` and
`with_exclusive_relays` from `Scope::new()`. A setting not given inherits its
outer value. `Scope::root()` instead sets every setting to fava's built-in default (no account,
relay work on, no on-relays, no exclusive set), so it inherits nothing from the app's defaults and
later calls change only what they name: `Scope::root().with_use_relays(false)` is local data only.
`clear_account()` and `clear_exclusive_relays()` remove an inherited account override
or exclusive relay set. `account()`, `use_relays()`, `on_relays()` and
`exclusive_relays()` read back what a `Scope` sets; the clearable two return a `Setting`
(`Inherit`, `Set` or `Clear`). `ResolvedScope` applies a `Scope` and exposes the complete context
used by other owners.

```rust
use fava_primitives::RelayUrl;
use fava_scope::{ResolvedScope, Scope};

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let context = ResolvedScope::from(Scope::new().with_exclusive_relays([relay.clone()]));
assert_eq!(context.work_relays(), &[relay].into());
assert!(!context.uses_routers());
```

`on_relays` adds destinations to routers. An `exclusive_relays` set replaces network destinations,
suppresses routers and clears `on_relays`. Read admission is unrestricted without exclusivity;
with exclusivity, an event qualifies once a relay in the exclusive set accepts it or returns it
on a REQ. A publication awaiting its first qualifying relay remains outside that selection.

`use_relays(false)` prevents REQs and publishing delivery; it does not hide events already known
locally. Publishing with relay work disabled fails rather than creating an undeliverable intent.
An empty exclusive set suppresses routing and creates no relay work. Defaults use relay work,
no account override, no additive destinations and no exclusive set.
