//! `fixture`: what the scripts need that is not fava's to give. `seed` puts an event on a relay
//! through a client that shares nothing with the session; `occurrences` reads where an event
//! cache saw an event. Nothing here is a showcase.

use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava::{Fava, Signer};
use fava_event_builder::EventBuilder;
use fava_event_store::EventCache;
use fava_primitives::{Event, EventId, FilterSnapshot, RelayUrl};
use fava_relay_pools::FavaRelayPools;
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;

use super::assembly::EventCacheObject;
use super::params;
use crate::module::{Failure, Function, Module};
use crate::value::{Native, Value};

/// A cache of its own for the Fava `seed` publishes through.
fn memory_cache() -> Arc<dyn EventCache> {
    Arc::new(fava_event_store::EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).unwrap(),
        ),
    ))
}

pub(super) fn fixture() -> Module {
    Module::new("fixture")
        .function(Function::asynchronous(
            "seed",
            None,
            params![
                ("signer", "&LocalSigner"),
                ("relay", "RelayUrl"),
                ("draft", "EventBuilder")
            ],
            "pub async fn seed(signer: &LocalSigner, relay: RelayUrl, draft: EventBuilder) -> Result<Event, String>",
            "Signs the draft as the signer and publishes it to the relay through a Fava of its own, which shares no cache with the session; returns the signed event once the relay accepted it.",
            |call| async move {
                let signer = call.local_signer(0)?.clone();
                let relay = call.relay_url(1)?;
                let draft = call.builder(2)?.clone();
                let seeder = Fava::new(
                    MemoryPublicationStore::new(),
                    memory_cache(),
                    FavaRelayPools::builder(Arc::new(WebSocketTransport::new())),
                    [],
                )
                .map_err(|error| Failure::call(&error))?;
                seed(&seeder, signer, relay, draft)
                    .await
                    .map(|event| Value::Native(Native::Event(Box::new(event))))
                    .map_err(Failure::Call)
            },
        ))
        .function(Function::sync(
            "occurrences",
            None,
            params![("cache", "&EventStore"), ("id", "EventId")],
            "pub fn occurrences(cache: &EventStore, id: EventId) -> Vec<RelayUrl>",
            "The relays this event cache saw the event on, as the cache retains them.",
            |call| {
                let cache = call.app_arg::<EventCacheObject>(0, "EventStore")?;
                let id = call.event_id(1)?;
                Ok(Value::List(
                    occurrences_of(&cache.0, id)
                        .into_iter()
                        .map(Value::Text)
                        .collect(),
                ))
            },
        ))
}

/// Signs `draft` as `signer` and publishes it to `relay` through `seeder`, then returns the
/// signed event once the relay accepted it. The draft's explicit fields survive signing.
async fn seed(
    seeder: &Fava,
    signer: LocalSigner,
    relay: RelayUrl,
    draft: EventBuilder,
) -> Result<Event, String> {
    let signer = Arc::new(signer);
    let event = signer
        .sign(draft)
        .await
        .map_err(|error| format!("{error:?}"))?;
    let publication = seeder
        .publish(Arc::new(event.clone()))
        .with_session(signer)
        .only_on_relays([relay.clone()])
        .start()
        .map_err(|error| format!("{error:?}"))?;
    let mut progress = seeder
        .publication(publication)
        .expect("an admitted publication is readable");
    while !progress
        .snapshot()
        .record
        .accepted_relays()
        .contains(&relay)
    {
        progress
            .changed()
            .await
            .map_err(|error| format!("{error:?}"))?;
    }
    Ok(event)
}

/// The relays a cache saw an event on.
fn occurrences_of(cache: &Arc<dyn EventCache>, id: EventId) -> Vec<String> {
    cache
        .query(&[FilterSnapshot::new().id(id)], None)
        .first()
        .map(|held| held.relays.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use fava_event_builder::Draft;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use e2e_support::MemoryPublicationStore;
    use fava::Fava;
    use fava_relay::{
        BoxFuture, ClientMessage, RelayMessage, Transport, TransportConnection, TransportError,
        TransportSession,
    };
    use tokio::sync::mpsc;

    use super::*;

    struct AcceptingTransport(Arc<AtomicUsize>);

    impl Transport for AcceptingTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let accepted = Arc::clone(&self.0);
            Box::pin(async move {
                let (incoming, received) = mpsc::channel(1);
                Ok(TransportSession {
                    connection: Arc::new(AcceptingWriter { incoming, accepted }),
                    incoming: received,
                })
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct AcceptingWriter {
        incoming: mpsc::Sender<Result<RelayMessage, TransportError>>,
        accepted: Arc<AtomicUsize>,
    }

    impl TransportConnection for AcceptingWriter {
        fn close(&self) {}

        fn write(&self, message: ClientMessage) -> BoxFuture<Result<(), TransportError>> {
            let incoming = self.incoming.clone();
            let accepted = Arc::clone(&self.accepted);
            Box::pin(async move {
                if let ClientMessage::Event(event) = message {
                    accepted.fetch_add(1, Ordering::SeqCst);
                    incoming
                        .send(Ok(RelayMessage::Ok {
                            event_id: event.id,
                            accepted: true,
                            message: None,
                        }))
                        .await
                        .map_err(|_| TransportError::new("test receiver closed"))?;
                }
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn ephemeral_seed_completes_on_actual_acceptance() {
        let accepted = Arc::new(AtomicUsize::new(0));
        let seeder = Fava::new(
            MemoryPublicationStore::new(),
            memory_cache(),
            FavaRelayPools::builder(Arc::new(AcceptingTransport(Arc::clone(&accepted)))),
            [],
        )
        .unwrap();
        let draft = EventBuilder::new().kind(20001).set_content("ephemeral");
        let event = tokio::time::timeout(
            Duration::from_secs(1),
            seed(
                &seeder,
                LocalSigner::generate(),
                RelayUrl::parse("wss://relay.example").unwrap(),
                draft,
            ),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        assert_eq!(event.verify(), Ok(()));
    }
}
