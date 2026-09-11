# fava-relay-pools

Receives the demand for relay connections: one `Relay` per URL, kept connected
while anything holds it.

```rust,ignore
use fava_relay::RelayContext;
use fava_relay_pools::RelayPool;

let pool = RelayPool::new(RelayContext::with_events(transport, events));
let first = pool.relay(url.clone());
let second = pool.relay(url); // the same relay and connection as `first`
drop((first, second));        // nothing holds it: the connection closes
```

The pool keeps only a weak handle per URL. Asking again after every handle was
dropped makes a new relay, which connects again. `Fava` builds the pool and
gives it out as `fava.relays()`.

`pool.shutdown()` closes every relay made from it. Awaiting the future proves
their tasks finished.

See [relays](../../docs/architecture/relays.md) and
[resource demand](../../docs/architecture/resource-demand.md).
