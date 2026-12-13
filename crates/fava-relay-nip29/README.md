# fava-relay-nip29

Khatru/`relay29`-style NIP-29 relay-based groups built on [`fava-relay-server`](../fava-relay-server),
`fava-event-store`, `fava-event-builder`, and `fava-signer` — with zero client dependencies in
`[dependencies]`.

`fava-relay-nip29` enforces NIP-29 group creation (`9007`), deletion (`9008`), membership & roles
(`9000`, `9001`, `9021`, `9022`), metadata replacement (`9002`), group-scoped event deletion (`9005`),
invite creation/expiry (`9009`), pin lists (`9010`), distinct access flags (`private`, `restricted`,
`hidden`, `closed`) without existence oracles, `supported_kinds`, optional `previous` tag checking,
and monotonic relay-signed `39000`–`39003`/`39005` state events.

## Quickstart

```rust
use std::sync::Arc;

use fava_event_store::{EventCache, EventStore};
use fava_event_store_memory::MemoryStoreBackend;
use fava_relay_nip29::{Nip29Relay, PreviousTagPolicy};
use fava_relay_server::{AuthConfig, RelayInfo, RelayServer};
use fava_signer_local::LocalSigner;

# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let store: Arc<dyn EventCache> = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
let signer = Arc::new(LocalSigner::generate());

let server = RelayServer::builder(store);
let nip29 = Nip29Relay::builder(server.store(), signer)
    .previous_tag_policy(PreviousTagPolicy::VerifyKnown)
    .build()?;

let info = RelayInfo {
    name: Some("My NIP-29 Relay".into()),
    ..Default::default()
};

let handle = server
    .policy(nip29)
    .info(info)
    .auth(AuthConfig::default())
    .build()
    .bind("127.0.0.1:0")
    .await?;

assert!(handle.url().as_str().starts_with("ws://127.0.0.1:"));
handle.shutdown().await;
# Ok(())
# }
```

> **Note on `hidden` groups and NIP-42 `AUTH`**: To prevent existence oracles, `hidden` groups
> never fast-fail `REQ` with `CLOSED "auth-required: ..."`. Clients reading `hidden` groups must
> authenticate proactively via NIP-42 on connect rather than waiting for a reactive challenge.
