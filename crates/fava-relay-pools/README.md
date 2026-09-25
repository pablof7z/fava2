# fava-relay-pools

Owns stable `(URL, required read-authentication account)` membership: exactly
one retained `Relay` per pair. Equal pairs share a relay and connection;
different accounts, including `None` versus an account, do not. Connection
demand and protocol execution remain inside each relay.

```rust
# use fava_event_store_sqlite::SqliteEventStore;
# use fava_events::Events;
# use fava_relay::channel_transport::ChannelTransport;
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
# let dir = std::env::temp_dir().join(format!("fava-relay-pools-readme-{}", std::process::id()));
# std::fs::create_dir_all(&dir)?;
# let store: SqliteEventStore = SqliteEventStore::create(dir.join("events.sqlite"), Default::default())?;
# let events = Events::new(store);
# let (transport, _control) = ChannelTransport::new();
# let url: nostr::prelude::RelayUrl = "wss://relay.example".parse()?;
use fava_relay::Relay;
use fava_relay_pools::RelayPool;

let pool = RelayPool::new(move |url| Relay::new(url, transport.clone(), events.clone()));
let first = pool.relay(url.clone());
let second = pool.relay(url); // the same stable relay identity as `first`
assert!(first.is_same(&second));
let demand = first.connect();
drop(demand);                 // only this relay's connection can close
# std::fs::remove_dir_all(&dir)?;
# Ok(())
# }
```

The pool keeps a strong handle per `(URL, required account)` pair and knows
none of the relay's transport, events, authentication, timeout, document, or
protocol dependencies. Its construction closure still receives only the URL;
the pool applies the required account, if any, to the constructed relay before
retaining it. `Fava` captures assembly dependencies in that URL-only closure
and gives the pool out as `fava.relays()`.

`pool.shutdown()` closes every relay made from it. Awaiting the future proves
their tasks finished.

See [relays](../../docs/specs/relays.md).
