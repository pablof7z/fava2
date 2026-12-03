# fava-relay-pools

Pools single-socket Nostr relay handles per relay URL.

`FavaRelayPools` owns a shared pool of `fava_relay::Relay` handles. Unauthenticated work across
any number of accounts shares one `Relay` (one WebSocket) per URL. Once a `Relay` becomes
attributed to an account, lookups for that account reuse it while lookups for other accounts spawn
a separate unauthenticated `Relay` for the same URL.

## Create a pool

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
// `FavaBuilder::build` takes the builder and completes it with its own input and NIP-42
// `auth_policies(...)`. `req_debounce` is how long each relay holds new subscriptions for others
// to join before it writes them (default 5 ms).
let pools = FavaRelayPools::builder(transport)
    .req_debounce(std::time::Duration::from_millis(5))
    .auth_policies(vec![])
    .build(input);
# }
```

Cloning `FavaRelayPools` shares the pool and its dependencies.

## Get a relay

Call `relay(url, account)` inside a Tokio runtime. Selection prefers an exact account match, then
an unattributed relay, and creates a fresh unauthenticated `Relay` only when neither exists.

```rust
# use fava_relay_pools::FavaRelayPools;
# use fava_primitives::{FilterSnapshot, PublicKey};
# fn example(pools: FavaRelayPools, alice: PublicKey) -> Result<(), Box<dyn std::error::Error>> {
let url = "wss://relay.example".parse()?;
let relay = pools.relay(url, Some(alice));
let request = relay.request(vec![FilterSnapshot::new().author(alice)], Default::default());
println!("request progress: {:?}", request.progress().snapshot());
# Ok(())
# }
```

Requests and sends on the returned `Relay` drive its connection work and expose its progress.

## List the relays

`relays()` returns a `Live<Arc<[Relay]>>` snapshot ordered by `(url, creation_order)`. It
republishes when `relay` creates a relay or prunes redundant disconnected idle extras, always
retaining at least one `Relay` per known URL. Reading it creates nothing and opens no connection.

```rust
# use fava_relay_pools::FavaRelayPools;
# fn example(pools: FavaRelayPools) {
for relay in pools.relays().snapshot().iter() {
    println!("{} {:?}", relay.url(), relay.connection().snapshot());
}
# }
```

The pool retains at least one created relay per URL until its last `FavaRelayPools` handle is
dropped. Returned relay handles and their retained work can outlive the pool.

## Swift

With the `uniffi` feature `FavaRelayPoolsBuilder(transport:)` and `reqDebounce(_:)` build the pool's
configuration for `Fava`. See [Swift bindings](../../docs/specs/swift-bindings.md).
