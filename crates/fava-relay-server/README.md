# fava-relay-server

A thin, composable Nostr relay server over `fava-event-store` (`fava-event-store-sqlite`,
`fava-event-store-memory`, or any custom `StoreBackend`), with programmable Khatru-style write and
read policies, server-side NIP-42 `AUTH`, and same-port NIP-11 HTTP metadata.

`fava-relay-server` handles NIP-01 wire framing, cryptographic verification, replaceable and
addressable ordering, NIP-09 deletion, NIP-40 expiration, ephemeral non-persistence, gap-free
backfill-to-live subscription handoff, slow-peer isolation, and graceful shutdown flush without
requiring any client-only services.

## Custom Relay Example

```rust
use std::collections::BTreeSet;
use std::sync::Arc;

use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_primitives::{Event, FilterSnapshot, PublicKey};
use fava_relay_server::{
    AuthConfig, ConnectionContext, ReadDecision, RelayInfo, RelayPolicy, RelayServer,
    WriteDecision,
};

struct PersonalPolicy {
    owners: BTreeSet<PublicKey>,
}

#[async_trait::async_trait]
impl RelayPolicy for PersonalPolicy {
    async fn on_write(&self, ctx: &ConnectionContext, event: &Event) -> WriteDecision {
        if ctx.authenticated_pubkeys.is_empty() {
            return WriteDecision::Reject("auth-required: authenticate to publish".into());
        }
        if !self.owners.contains(&event.pubkey) {
            return WriteDecision::Reject("restricted: only owners may publish".into());
        }
        WriteDecision::Accept
    }

    async fn on_req(
        &self,
        ctx: &ConnectionContext,
        _subscription_id: &str,
        _filters: &[FilterSnapshot],
    ) -> ReadDecision {
        if ctx.authenticated_pubkeys.is_empty() {
            ReadDecision::Close("auth-required: authenticate to subscribe".into())
        } else {
            ReadDecision::Allow
        }
    }

    fn can_read_event(&self, ctx: &ConnectionContext, event: &Event) -> bool {
        event.kind != 1059 || ctx.authenticated_pubkeys.contains(&event.pubkey)
    }
}

# #[tokio::main]
# async fn main() -> std::io::Result<()> {
let store = Arc::new(EventStore::new(MemoryStoreBackend::unbounded()));
let policy = PersonalPolicy {
    owners: BTreeSet::new(),
};
let info = RelayInfo {
    name: Some("my-personal-relay".into()),
    description: Some("Composable relay built with fava-relay-server".into()),
    ..Default::default()
};

let handle = RelayServer::builder(store)
    .policy(policy)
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
