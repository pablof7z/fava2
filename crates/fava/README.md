# fava

Assembles fava-accounts, fava-events, fava-observations, fava-routing, fava-publications and
fava-subscriptions behind the app's scoped operations. fava-relay and fava-publications use the
same fava-events handoff. fava-events processes records
on its own worker, makes resolved cache inputs readable and notifies fava-observations; fava owns no
per-record queue or worker.

Construction installs the cache and fava-publications once in
`FavaEvents`; reads call `FavaEvents::query(filters)`. fava-events combines those records; fava forwards the result
to fava-observations for scope admission and live ownership.

`Fava::new(publication_store, event_cache, transport)` requires an event cache. Choose a physical
backend such as fava-event-store-sqlite or fava-event-store-memory. Publication intent storage is separate: it owns
the body, resolved scope, destinations and answers needed to resume unfinished publishing.

```rust
use std::sync::Arc;
use std::num::NonZeroUsize;
use fava::{Fava, Scope, Sources, Update};
use fava_accounts::Signer;
use fava_event_model::EventRecord;
use fava_event_store::EventStore;
use fava_event_store_memory::MemoryStoreBackend;
use fava_publications_store_json::JsonPublicationStore;
use fava_relay::{BoxFuture, Transport, TransportError, TransportSession};
use fava_signer_local::LocalSigner;
use nostr::prelude::{EventBuilder, Filter, Keys, Kind, RelayUrl};

# // Stands in for a real `Transport` (`fava-transport-websocket`, for an actual app); this
# // doctest runs offline, and every assertion below is satisfied locally either way.
# struct OfflineTransport;
# impl Transport for OfflineTransport {
#     fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
#         Box::pin(async { Err(TransportError::new("doctest: no network")) })
#     }
#     fn document(
#         &self,
#         _: RelayUrl,
#     ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
#         Box::pin(async { Err(TransportError::new("doctest: no network")) })
#     }
# }
#
# #[tokio::main]
# async fn main() -> Result<(), Box<dyn std::error::Error>> {
let cache = Arc::new(EventStore::new(MemoryStoreBackend::new(
    NonZeroUsize::new(1000).unwrap(),
)));
let directory = std::env::temp_dir().join(format!(
    "fava-readme-doctest-{}-{}",
    std::process::id(),
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos()
));
let fava = Fava::new(
    JsonPublicationStore::new(directory),
    cache,
    Arc::new(OfflineTransport),
)?;
let signer = Arc::new(LocalSigner::new(Keys::generate()));
let account = signer.public_key();
fava.accounts().add_signer(signer);
fava.accounts().select_account(account)?;
fava.apply(Scope {
    account: Update::set(Some(account)),
    sources: Sources {
        exclusive_relays: Update::set(Some([RelayUrl::parse("wss://relay.example")?].into())),
        ..Default::default()
    },
});
let filter = Filter::new().kind(Kind::TextNote);
let subscription = fava.default().subscribe(filter.clone());
let records = subscription.events();
let mut changes = records.changes();
let signed = fava.default().sign(EventBuilder::new(Kind::TextNote, "hello"))?;
let publication = fava.default().publish(EventRecord::new(Arc::new(signed.into()), Default::default()))?;
assert!(fava.default().publication(publication).is_some());
assert_eq!(fava.default().query(&[filter.clone()]).len(), 1);
assert_eq!(fava.default().count(&[filter]), 1);
while records.snapshot().is_empty() {
    changes.changed().await?;
}
assert_eq!(records.snapshot().len(), 1);
# Ok(())
# }
```

`Scoped::query`, `count` and `subscribe` use fava-observations' one selection implementation. Seeding
asks fava-events to combine the cache with unfinished publications. Count ignores filter limits. A
subscription combines an Observation handle with a relay-demand handle; its `events()` and
`requests()` retain that composition independently of the original `Fava` handle.

`Scoped::query` returns `Vec<Arc<Event>>`; `Subscription::events()` exposes
`Live<Arc<[Arc<Event>]>>`. Filter limits bound stored seeds, including seeds fetched on refilter;
still-matching held bodies remain, and later matches can grow the live list beyond those limits. Relay association changes alone
do not change the event-body list.

`Subscription::sample()` samples results, demands and each relay's progress from independent
owners. It is not an atomic snapshot across them. Live values carry wake signals: arm a changes
cursor, read the current snapshot, await a wake and read again.

Unfinished publications remain a source for reads while the fava-events handoff is being processed.
Live observation delivery follows that processing; returning from the producer callback does
not mean an observation already consumed the record. Relay attribution initially expresses
intent. Signing and relay answers merge later by event ID. Physical cache writes remain
asynchronous. Construction loads publications silently, installs their fixed query dependency
in fava-events, attaches its producer callback, then resumes delivery. Restore account/signers and operation defaults separately
on each app launch; restored publications retain their own saved scopes. Publishing, restoring
delivery work and relay-enabled subscriptions require Tokio.
