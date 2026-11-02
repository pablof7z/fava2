# fava-relay-pools

Creates and reuses Nostr relay handles by relay URL and required account.

`FavaRelayPools` owns a shared registry of `fava_relay::Relay` handles. The first lookup creates
a relay with the supplied transport and event callback; later lookups for the same key return
clones of that handle.

## Create a registry

Supply an `Arc<dyn fava_relay::Transport>` and an `EventCallback`. Each relay sends the events it
accepted or showed, with that relay, to that callback.

```rust
# use std::sync::Arc;
# use fava_event_model::{EventCallback, EventInput};
# use fava_relay_pools::FavaRelayPools;
# fn example(transport: Arc<dyn fava_relay::Transport>) {
let on_record: EventCallback = Arc::new(|record| {
    println!("accepted event: {}", record.event.id);
});
// `FavaEvents::input()` supplies both callbacks; `settled` runs a task after every event given to
// `record` so far has been delivered or rejected, and a relay applies its `EOSE` through it.
let input = EventInput { record: on_record, settled: Arc::new(|task| task()) };
let pools = FavaRelayPools::new(transport, input);
# }
```

Cloning `FavaRelayPools` shares the registry and its dependencies.

## Get a relay

Call `relay(url, required_account)` inside a Tokio runtime. The key is
`(RelayUrl, Option<PublicKey>)`: different accounts, including `None`, identify separate relay
handles at the same URL.

```rust
# use fava_relay_pools::FavaRelayPools;
# use fava_primitives::{Filter, PublicKey};
# fn example(pools: FavaRelayPools, alice: PublicKey) -> Result<(), Box<dyn std::error::Error>> {
let url = "wss://relay.example".parse()?;
let relay = pools.relay(url, Some(alice));
let request = relay.request(vec![Filter::new().author(alice)], Default::default());
println!("request progress: {:?}", request.progress().snapshot());
# Ok(())
# }
```

Requests and sends on the returned `Relay` drive its connection work and expose its progress.

## List the relays

`relays()` returns a `Live` map of every relay the registry holds, keyed by
`(RelayUrl, Option<PublicKey>)`. It republishes when `relay` creates a relay, and the map never
shrinks. Reading it creates nothing and opens no connection.

```rust
# use fava_relay_pools::FavaRelayPools;
# fn example(pools: FavaRelayPools) {
for ((url, account), relay) in pools.relays().snapshot().iter() {
    println!("{url} {account:?} connected={}", relay.connected().snapshot());
}
# }
```

The registry retains each created relay until its last `FavaRelayPools` handle is dropped.
Returned relay handles and their retained work can outlive the registry.
