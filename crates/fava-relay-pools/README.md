# fava-relay-pools

Owns stable URL membership: exactly one retained `Relay` per URL. Connection
demand and protocol execution remain inside each relay.

```rust,ignore
use fava_relay::Relay;
use fava_relay_pools::RelayPool;

let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
let first = pool.relay(url.clone());
let second = pool.relay(url); // the same stable relay identity as `first`
assert!(first.is_same(&second));
let demand = first.connect();
drop(demand);                 // only this relay's connection can close
```

The pool keeps a strong handle per URL and knows none of the relay's transport,
events, authentication, timeout, document, or protocol dependencies. `Fava`
captures those in the URL-to-relay construction closure and gives the pool out
as `fava.relays()`.

`pool.shutdown()` closes every relay made from it. Awaiting the future proves
their tasks finished.

See [relays](../../docs/architecture/relays.md) and
[resource demand](../../docs/architecture/resource-demand.md).
