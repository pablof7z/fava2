# fava-napplets

Decodes and resolves read-only NIP-5D napplet manifests (kinds `5129`, `15129`, and `35129`) over `fava`.

Pinned to NIP-5D draft `nostr-protocol/nips#2303` (commit `15b70445009c0eda10e71afea9426d4d21c77577`).
Blossom artifact downloading, host sandboxing, and NAP capability brokering stay outside this crate.

## Decode a manifest and check shell compatibility

`NappletManifest::from_event` decodes a kind `5129` (snapshot), `15129` (root), or `35129` (named)
event. It checks the manifest kind, the single lowercase-hex `x` artifact hash, and the kind's `d`
tag rule; malformed optional tags are ignored and every original tag is kept in `manifest.tags`.

```rust
use fava_event_builder::{Draft, EventBuilder};
use fava_napplets::{KIND_NAPPLET_NAMED, NappletKind, NappletManifest};
use fava_primitives::Tag;
use fava_test_support::TestAccount;

let author = TestAccount::new("author").public_key();
let hash = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
let event = EventBuilder::new()
    .kind(KIND_NAPPLET_NAMED)
    .set_content("A feed viewer and editor hosted on Nostr")
    .tag(Tag::identifier("my-napplet"))
    .tag(Tag::custom("x", [hash]))
    .tag(Tag::custom("R", ["relay"]))
    .tag(Tag::custom("O", ["theme"]))
    .tag(Tag::custom("server", ["https://blossom.example.com"]))
    .tag(Tag::custom("title", ["My Napplet"]))
    .finalize(author)
    .unwrap();

let manifest = NappletManifest::from_event(&event).unwrap();
assert_eq!(manifest.kind, NappletKind::Named);
assert_eq!(manifest.d_tag(), "my-napplet");
assert_eq!(manifest.artifact_hash, hash);
assert!(manifest.is_supported_by(["relay"]));
assert_eq!(manifest.missing_capabilities(["theme"]), vec!["relay"]);
```

## Resolve a manifest live

`FavaNapplets` adds `napplet` and `napplets_by` on `Fava`. Both return a `fava::LiveQuery`, so
callers use `fava`'s ordinary routing, additive relay hints (`.on_relays(...)`), exclusive relays
(`.only_on_relays(...)`), `.sorted(By::Newest)`, and `.start()`.

```rust
# use std::sync::{Arc, Mutex};
# use fava::{Fava, Signer};
# use fava_event_builder::{Draft, EventBuilder};
# use fava_napplets::{FavaNapplets, KIND_NAPPLET_NAMED, NappletRef};
# use fava_primitives::{RelayUrl, Tag};
# use fava_publications::{PublicationRecord, PublicationStore, StoreFailure};
# use fava_test_support::TestAccount;
# use fava_transport_mock::MockTransport;
# #[derive(Clone, Default)]
# struct MemoryStore(Arc<Mutex<Vec<PublicationRecord>>>);
# impl PublicationStore for MemoryStore {
#     fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> { Ok(self.0.lock().unwrap().clone()) }
#     fn save(&self, publication: &PublicationRecord) -> Result<(), StoreFailure> {
#         let mut records = self.0.lock().unwrap();
#         records.retain(|record| record.id != publication.id);
#         records.push(publication.clone());
#         Ok(())
#     }
# }
# #[tokio::main]
# async fn main() {
# let transport = MockTransport::new();
# let relay = RelayUrl::parse("wss://relay.example").unwrap();
# let author = TestAccount::new("author");
# let hash = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
# let signed = author.signer().sign(
#     EventBuilder::new()
#         .kind(KIND_NAPPLET_NAMED)
#         .set_content("Calendar applet")
#         .tag(Tag::identifier("calendar"))
#         .tag(Tag::custom("x", [hash])),
# ).await.unwrap();
# transport.relay(&relay).store([signed]);
# let fava = Fava::new(
#     MemoryStore::default(),
#     Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
#     fava_relay_pools::FavaRelayPools::builder(Arc::new(transport)),
#     [],
# ).unwrap();
let reference = NappletRef::named(author.public_key(), "calendar").unwrap();
let resolved = fava.napplet(&reference).on_relays([relay]).start();
let mut live = resolved.live();
while live.snapshot().is_empty() {
    live.changed().await.unwrap();
}
assert_eq!(live.snapshot().iter().next().unwrap().artifact_hash, hash);
# }
```

To read only what is already cached locally, pass `reference.filter()` to `fava.query(...)`.
