# fava-relay-pools

Creates and reuses Nostr relay handles by relay URL.

`FavaRelayPools` owns a shared registry of `fava_relay::Relay` handles. The first lookup creates
a relay with the supplied transport and event callback; later lookups for the same key return
clones of that handle.

## Create a registry

`FavaRelayPools::builder(transport)` takes an `Arc<dyn fava_relay::Transport>`; `build(input)`
completes it with an `EventInput`. Each relay sends the events it
accepted or showed, with that relay, to its `record` callback.

```rust
# use std::sync::Arc;
# use fava_event_model::{EventInput, EventRecorder};
# use fava_relay_pools::FavaRelayPools;
# fn example(transport: Arc<dyn fava_relay::Transport>) {
let on_record: EventRecorder = Arc::new(|record, _then| {
    println!("accepted event: {}", record.event.id);
});
// `FavaEvents::input()` supplies both callbacks; `record` also takes the continuation that runs
// once the event was handled (a relay passes one when a request listens with `on_event_seen`),
// `settled` runs a task after every event given to `record` so far has been delivered or
// rejected, and a relay applies its `EOSE` through it.
let input = EventInput { record: on_record, settled: Arc::new(|task| task()) };
// `FavaBuilder::build` takes the builder and completes it with its own input. `req_debounce` is how
// long each relay holds new subscriptions for others to join before it writes them (default 5 ms).
let pools = FavaRelayPools::builder(transport)
    .req_debounce(std::time::Duration::from_millis(5))
    .build(input);
# }
```

Cloning `FavaRelayPools` shares the registry and its dependencies.

## Get a relay

Call `relay(url)` inside a Tokio runtime. One URL is one relay handle, whichever account asks.

```rust
# use fava_relay_pools::FavaRelayPools;
# use fava_primitives::{FilterSnapshot, PublicKey};
# fn example(pools: FavaRelayPools, alice: PublicKey) -> Result<(), Box<dyn std::error::Error>> {
let url = "wss://relay.example".parse()?;
let relay = pools.relay(url);
let request = relay.request(vec![FilterSnapshot::new().author(alice)], Default::default());
println!("request progress: {:?}", request.progress().snapshot());
# Ok(())
# }
```

Requests and sends on the returned `Relay` drive its connection work and expose its progress.

## List the relays

`relays()` returns a `Live` map of every relay the registry holds, keyed by
`RelayUrl`. It republishes when `relay` creates a relay, and the map never
shrinks. Reading it creates nothing and opens no connection.

```rust
# use fava_relay_pools::FavaRelayPools;
# fn example(pools: FavaRelayPools) {
for (url, relay) in pools.relays().snapshot().iter() {
    println!("{url} {:?}", relay.connection().snapshot());
}
# }
```

The registry retains each created relay until its last `FavaRelayPools` handle is dropped.
Returned relay handles and their retained work can outlive the registry.

## Swift

With the `uniffi` feature `FavaRelayPoolsBuilder(transport:)` and `reqDebounce(_:)` build the pool's
configuration for `Fava`. See [Swift bindings](../../docs/specs/swift-bindings.md).
