# fava

The Nostr SDK entry point for scoped signing, publishing, queries and live subscriptions.

Assembles fava-accounts, fava-events, fava-observations, fava-routing, fava-publications and
fava-subscriptions behind the app's scoped operations. fava-relay and fava-publications use the
same fava-events handoff.

`Fava::new(publication_store, event_cache, transport)` requires an event cache. Choose a physical
backend such as fava-event-store-sqlite or fava-event-store-memory. Publication intent storage is separate: it owns
the event, resolved scope, destinations and answers needed to resume unfinished publishing.

```rust
use std::sync::Arc;
use std::num::NonZeroUsize;
use fava::{Fava, ObservationChange, Scope, Sources, Update};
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
let (received, mut changes) = tokio::sync::mpsc::unbounded_channel();
let subscription = fava.default().subscribe(filter.clone(), Arc::new(move |change| {
    let _ = received.send(change);
}));
let signed = fava.default().sign(EventBuilder::new(Kind::TextNote, "hello"))?;
let publication = fava.default().publish(EventRecord::new(Arc::new(signed.into()), Default::default()))?;
assert!(fava.default().publication(publication).is_some());
assert_eq!(fava.default().query(&[filter.clone()]).len(), 1);
while let Some(change) = changes.recv().await {
    match change {
        ObservationChange::AddedOrUpdated(event) => {
            println!("{}: {}", event.id, event.content);
            break;
        }
        ObservationChange::Removed(id) => println!("removed {id}"),
    }
}
# Ok(())
# }
```

`Scoped::query` and `subscribe` use fava-observations' one selection implementation. fava-observations
backfills by asking fava-events directly to combine the cache with unfinished publications. A
subscription combines an Observation handle with a relay-demand handle. It delivers its backfill
through `on_change` before `subscribe` returns, then delivers later `ObservationChange` items
serially: `AddedOrUpdated(Arc<Event>)` or `Removed(EventId)`.

`Scoped::query` returns `Vec<Arc<Event>>`. Subscription callbacks receive event membership and
signature changes; `requests()` exposes relay demand and each relay's progress independently.
Keeping the subscription or its requests value retains that observation and demand independently
of the original `Fava` handle. Backfill limits apply to stored events; later matches can grow the
selection beyond them.

A publication's relay attribution initially expresses intent. Construction loads publications silently, installs their fixed query dependency
in fava-events, attaches its producer callback, then resumes delivery. Restore account/signers and operation defaults separately
on each app launch; restored publications retain their own saved scopes. Publishing, restoring
delivery work and relay-enabled subscriptions require Tokio.
