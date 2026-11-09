# fava-scope

Owns the resolved operation context: the session (a signer, or a read-only public key), whether
relay work is enabled, additive relay destinations and an optional exclusive relay set. It holds no
registry of signers, routing or event state. Every read uses the configured event cache.

`Scope` is one plain value. Apps never build it: `fava`'s `subscribe`, `publish` and `query`
builders chain `on_relays`, `only_on_relays`, `use_relays` and `with_session`, and fill a `Scope`
from them and the logged-in session when the operation starts. `Scope::default()` plus
`with_session`, `with_use_relays`, `with_on_relays` and `with_exclusive_relays` exist for the owner
crates that receive one.

A `Session` is who operations act as: `Session::Signer(signer)` signs, and its public key is who
reads and publishes run as; `Session::ReadOnly(key)` acts as a key and has no signer. A `PublicKey`
or an `Arc` of a signer converts into one. `Scope::session()` is the session reads and publishes
run as; `signer()` is `None` for a read-only scope, which is one with no session or a read-only
one. Sessions compare a key by value and a signer by identity (`Signer(bob)` never equals
`ReadOnly(bob)`); scopes are not serializable.

```rust
use fava_scope::{Scope, Session};
# let bob = fava_test_support::TestAccount::new("bob").public_key();

let as_bob = Scope::default().with_session(bob);
assert_eq!(as_bob.session().map(Session::public_key), Some(bob));
assert!(as_bob.signer().is_none());
```

```rust
use fava_primitives::RelayUrl;
use fava_scope::Scope;

let relay = RelayUrl::parse("wss://relay.example").unwrap();
let context = Scope::default().with_exclusive_relays([relay.clone()]);
assert_eq!(context.work_relays(), &[relay].into());
assert!(!context.uses_routers());
```

`on_relays` adds destinations to routers. An `exclusive_relays` set replaces network destinations,
suppresses routers and clears `on_relays`. Read admission is unrestricted without exclusivity;
with exclusivity, an event qualifies when a relay in the exclusive set accepted or returned it
on a REQ, or an active publication currently intends to send it there. The shared cache keeps
current intentions separately from confirmed provenance.

`use_relays(false)` prevents REQs and publishing delivery; it does not hide events already known
locally. Publishing with relay work disabled fails rather than creating an undeliverable intent.
An empty exclusive set suppresses routing and creates no relay work. The default uses relay work,
no session, no additive destinations and no exclusive set.

## Swift

With the `uniffi` feature `Session` is a Swift object: `Session.readOnly(key:)`,
`Session.signer(signer:)` (an `AnySigner`) and `publicKey()`. See
[Swift bindings](../../docs/specs/swift-bindings.md).
