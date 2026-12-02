# fava-napplets

Decodes and resolves read-only NIP-5D napplet manifests (kinds `5129`, `15129`, and `35129`) over `fava`.

Blossom artifact downloading, host sandboxing, and NAP capability brokering stay outside this crate.

## Decode a manifest and check shell compatibility

`NappletManifest::from_event` decodes a kind `5129` (snapshot), `15129` (root), or `35129` (named)
event. It checks the manifest kind, the single lowercase-hex `x` artifact hash (rejecting NIP-5A
`aggregate` markers), and the kind's `d` tag rule; malformed optional tags (including non-origin
`server` URLs) are ignored and every original tag is kept in `manifest.tags`.

```rust
use fava_event_builder::{Draft, EventBuilder};
use fava_napplets::{KIND_NAPPLET_NAMED, NappletConvention, NappletKind, NappletManifest};
use fava_primitives::Tag;
use fava_test_support::TestAccount;

let author = TestAccount::new("author").public_key();
let hash = "186ea5fd14e88fd1ac49351759e7ab906fa94892002b60bf7f5a428f28ca1c99";
let icon_hash = "ae7a3bd1a3fa9d824d0e64a6f57fe6cb4dd80c423786b6a2ecb94d587c94c75a";
let event = EventBuilder::new()
    .kind(KIND_NAPPLET_NAMED)
    .set_content("A feed viewer and editor hosted on Nostr")
    .tag(Tag::identifier("my-napplet"))
    .tag(Tag::custom("x", [hash]))
    .tag(Tag::custom("z", ["feed"]))
    .tag(Tag::custom("i", ["napplet:feed/open"]))
    .tag(Tag::custom("R", ["relay"]))
    .tag(Tag::custom("O", ["theme"]))
    .tag(Tag::custom("O", ["intent"]))
    .tag(Tag::custom("icon", [icon_hash, "image/png"]))
    .tag(Tag::custom("server", ["https://blossom.example.com/"]))
    .tag(Tag::custom("title", ["My Napplet"]))
    .finalize(author)
    .unwrap();

let manifest = NappletManifest::from_event(&event).unwrap();
assert_eq!(manifest.kind, NappletKind::Named);
assert_eq!(manifest.display_title(), Some("My Napplet"));
assert_eq!(manifest.d_tag(), "my-napplet");
assert_eq!(manifest.artifact_hash, hash);
assert_eq!(manifest.servers, vec!["https://blossom.example.com"]);
assert_eq!(manifest.icon.as_ref().unwrap().extension(), "png");

assert!(manifest.is_supported_by(["relay"]));
assert_eq!(manifest.missing_capabilities(["theme"]), vec!["relay"]);
assert_eq!(manifest.exposed_capabilities(["relay", "theme"]), vec!["relay", "theme"]);
assert!(manifest.supports_intent("napplet:feed/open"));
assert!(manifest.is_intent_handler_for(["relay", "intent"]));
assert_eq!(
    manifest.intents[0].convention(),
    Some(NappletConvention::new("feed", "open").unwrap())
);
```

## Resolve and discover manifests live

`FavaNapplets` adds `napplet`, `napplets`, `napplets_by`, `napplet_snapshots`, and
`napplet_lineage` on `Fava`. Each returns a `fava::LiveQuery<NappletManifest>`, so callers use
`fava`'s ordinary routing, additive relay hints (`.on_relays(...)`), exclusive relays
(`.only_on_relays(...)`), `.sorted(By::Newest)`, and `.start()`.

`NappletFilterExt` extends `fava::Filter` with `.archetypes(...)` (`#z`), `.intents(...)` (`#i`),
`.required_capabilities(...)` (`#R`), and `.optional_capabilities(...)` (`#O`) for composable
discovery queries alongside `napplets_filter()`, `manifest_filter()`, `snapshots_of_filter(...)`,
and `lineage_of_filter(...)`.

```rust
# use std::sync::{Arc, Mutex};
# use fava::{Fava, Signer};
# use fava_event_builder::{Draft, EventBuilder};
# use fava_napplets::{
#     FavaNapplets, KIND_NAPPLET_NAMED, NappletFilterExt, NappletRef, napplets_filter,
# };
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
#         .tag(Tag::custom("x", [hash]))
#         .tag(Tag::custom("z", ["calendar"])),
# ).await.unwrap();
# transport.relay(&relay).store([signed]);
# let fava = Fava::builder(
#     MemoryStore::default(),
#     Arc::new(fava_event_store::EventStore::new(fava_event_store_memory::MemoryStoreBackend::new(std::num::NonZeroUsize::new(1000).unwrap()))),
#     fava_relay_pools::FavaRelayPools::builder(Arc::new(transport)),
# )
# .build()
# .unwrap();
let reference = NappletRef::named(author.public_key(), "calendar").unwrap();
let resolved = fava.napplet(&reference).on_relays([relay.clone()]).start();
let mut live = resolved.live();
while live.snapshot().is_empty() {
    live.changed().await.unwrap();
}
assert_eq!(live.snapshot().iter().next().unwrap().artifact_hash, hash);

// Composable discovery over living apps (`15129` + `35129`) filtered by archetype:
let filter = napplets_filter().authors(author.public_key()).archetypes("calendar");
let calendars = fava.napplets(filter).on_relays([relay]).start();
# let mut cal_live = calendars.live();
# while cal_live.snapshot().is_empty() { cal_live.changed().await.unwrap(); }
# assert_eq!(cal_live.snapshot().len(), 1);
# }
```

To read only what is already cached locally, pass `reference.filter()` to `fava.query(...)`.
