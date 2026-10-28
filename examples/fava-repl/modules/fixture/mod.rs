//! `fixture`: what the scripts need that is not fava's to give. `seed` puts an event on a relay
//! through a client that shares nothing with the session; `sent` and `occurrences` read what a
//! relay sent and where the session's cache saw an event; `query` and `follow` are live reads
//! whose authors change, which need a `Live::map` closure no line can write until fava has a
//! reactive follows filter (`docs/specs/e2e-apps.md`, A75 item 4). Nothing here is a showcase.

use std::any::Any;
use std::collections::BTreeSet;
use std::sync::Arc;

use e2e_support::MemoryPublicationStore;
use fava::{Fava, Scope, Subscription};
use fava_event_builder::EventBuilder;
use fava_event_store::EventCache;
use fava_follows::follows;
use fava_live::{Changes, Live, Value as Settable};
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl};
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;
use serde_json::json;

use super::params;
use crate::collect::{collect_events, live_author_filters, subscribe_on, wait_for_events};
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::run::memory_cache;
use crate::value::{AppObject, Collected, LiveView, Native, Value};

fn events_value(events: &[Arc<Event>]) -> Value {
    Value::List(
        events
            .iter()
            .map(|event| Value::Native(Native::Event(event.as_ref().clone())))
            .collect(),
    )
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
                    Arc::new(WebSocketTransport::new()),
                    [],
                )
                .map_err(|error| Failure::call(&error))?;
                seed(&seeder, signer, relay, draft)
                    .await
                    .map(|event| Value::Native(Native::Event(event)))
                    .map_err(Failure::Call)
            },
        ))
        .function(Function::asynchronous(
            "sent",
            None,
            params![("relay", "RelayUrl"), ("filters", "&[Filter]")],
            "pub async fn sent(relay: RelayUrl, filters: &[Filter]) -> Result<Vec<SentEvent>, String>",
            "What the relay itself sends for the filters, read once it has sent EOSE: each event's id, creation time and the relays the session's cache saw it on.",
            |call| async move {
                let relay = call.relay_url(0)?;
                let filters = call.filters(1)?;
                sent(call.fava(), call.event_cache(), relay, filters).await
            },
        ))
        .function(Function::sync(
            "occurrences",
            None,
            params![("id", "EventId")],
            "pub fn occurrences(id: EventId) -> Vec<RelayUrl>",
            "The relays the session's event cache saw the event on, as the cache retains them.",
            |call| {
                let id = call.event_id(0)?;
                Ok(Value::List(
                    occurrences_of(call.event_cache(), id)
                        .into_iter()
                        .map(Value::Text)
                        .collect(),
                ))
            },
        ))
        .function(Function::sync(
            "query",
            None,
            params![
                ("relay", "RelayUrl"),
                ("direct", "PublicKey"),
                ("live_author", "PublicKey"),
                ("viewer", "PublicKey")
            ],
            "pub fn query(relay: RelayUrl, direct: PublicKey, live_author: PublicKey, viewer: PublicKey) -> Query",
            "A subscription to kind-1 notes on one relay whose authors are three branches of one live set: `direct` fixed, `live_author` a value `set_author` changes, and the keys `viewer`'s kind-3 list follows.",
            |call| {
                let relay = call.relay_url(0)?;
                let direct = call.public_key(1)?;
                let live_author = call.public_key(2)?;
                let viewer = call.public_key(3)?;
                let query = open_query(call.fava(), relay, direct, live_author, viewer);
                Ok(Value::Native(Native::App(Arc::new(query))))
            },
        ))
        .function(Function::sync(
            "follow",
            None,
            params![("kind", "Kind"), ("relay", "RelayUrl")],
            "pub fn follow(kind: Kind, relay: RelayUrl) -> Subscription",
            "A subscription to one kind on one relay whose author is the default scope's current account; `$fava.apply(..)` with another signer changes the authors of the same subscription and its relay demand.",
            |call| {
                let kind: Kind = call.kind(0)?;
                let relay: RelayUrl = call.relay_url(1)?;
                let authors = call
                    .fava()
                    .defaults()
                    .map(|defaults| defaults.account().into_iter().collect::<BTreeSet<_>>());
                let (subscription, events) = collect_events(
                    &call
                        .fava()
                        .scoped(Scope::new().with_exclusive_relays([relay])),
                    live_author_filters(kind, authors),
                );
                Ok(Value::Native(Native::Subscription(Arc::new(
                    Collected::new(subscription, events),
                ))))
            },
        ))
        .with_type(TypeBinding::new(
            "Query",
            vec![Function::sync(
                "set_author",
                Some(Receiver::Ref),
                params![("author", "PublicKey")],
                "pub fn set_author(&self, author: PublicKey)",
                "Sets the query's live author; the subscription's filters follow.",
                |call| {
                    let author = call.public_key(0)?;
                    call.app::<Query>()?
                        .author
                        .set(author)
                        .map_err(|error| Failure::call(&error))?;
                    Ok(Value::Null)
                },
            )],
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
    let scoped = seeder.scoped(
        Scope::new()
            .with_signer(Arc::new(signer))
            .with_exclusive_relays([relay.clone()]),
    );
    let event = scoped
        .sign(draft)
        .await
        .map_err(|error| format!("{error:?}"))?;
    let publication = scoped
        .publish(Arc::new(event.clone()))
        .map_err(|error| format!("{error:?}"))?;
    let mut progress = scoped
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

/// The relays the session's cache saw an event on.
fn occurrences_of(cache: &Arc<dyn EventCache>, id: EventId) -> Vec<String> {
    cache
        .query(&[Filter::new().id(id)], None)
        .first()
        .map(|held| held.relays.iter().map(ToString::to_string).collect())
        .unwrap_or_default()
}

async fn sent(
    fava: &Fava,
    cache: &Arc<dyn EventCache>,
    relay: RelayUrl,
    filters: Vec<Filter>,
) -> Result<Value, Failure> {
    let (subscription, mut records) = subscribe_on(fava, relay, filters);
    let level = wait_for_events(&subscription, &mut records, |_, _| true)
        .await
        .map_err(|error| Failure::Call(error.message().to_owned()))?;
    let mut events: Vec<_> = level.value().iter().collect();
    events.sort_by_key(|event| (event.created_at, event.id));
    Ok(Value::List(
        events
            .into_iter()
            .map(|event| {
                Value::from_json(json!({
                    "id": event.id.to_hex(),
                    "created_at": event.created_at.as_secs(),
                    "occurrences": occurrences_of(cache, event.id),
                }))
            })
            .collect(),
    ))
}

/// A live query kept across lines, with the author it lets a script change.
struct Query {
    /// Keeps the relay demand open.
    _subscription: Subscription,
    events: Live<Arc<[Arc<Event>]>>,
    author: Settable<PublicKey>,
}

fn open_query(
    fava: &Fava,
    relay: RelayUrl,
    direct: PublicKey,
    live_author: PublicKey,
    viewer: PublicKey,
) -> Query {
    let scope = fava.scoped(Scope::new().with_exclusive_relays([relay]));
    let followed = follows(&scope, Live::fixed(BTreeSet::from([viewer])));
    let author = Settable::new(live_author);
    let authors = Live::fixed(BTreeSet::from([direct]))
        .zip(&author.live())
        .zip(&followed)
        .map(|(chosen, followed)| {
            let (fixed, live) = &**chosen;
            fixed
                .iter()
                .copied()
                .chain([**live])
                .chain(followed.iter().copied())
                .collect::<BTreeSet<PublicKey>>()
        });
    let (subscription, events) =
        collect_events(&scope, live_author_filters(Kind::TEXT_NOTE, authors));
    Query {
        _subscription: subscription,
        events,
        author,
    }
}

impl AppObject for Query {
    fn type_name(&self) -> &'static str {
        "Query"
    }

    fn render(&self) -> serde_json::Value {
        let events = self.events.snapshot();
        json!({
            "event_count": events.len(),
            "events": events_value(&events).to_json(false),
        })
    }

    fn field(&self, name: &str) -> Option<Value> {
        match name {
            "events" => Some(Value::Native(Native::Live(LiveView::new(
                self.events.clone(),
                |events| events_value(events),
            )))),
            "event_count" => Some(Value::Number(self.events.snapshot().len().into())),
            _ => None,
        }
    }

    fn watch(&self) -> Vec<Changes> {
        vec![self.events.changes()]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use e2e_support::MemoryPublicationStore;
    use fava::Fava;
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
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
                    writer: Arc::new(AcceptingWriter { incoming, accepted }),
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
        incoming: mpsc::Sender<Result<InboundFrame, TransportError>>,
        accepted: Arc<AtomicUsize>,
    }

    impl TransportWriter for AcceptingWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let incoming = self.incoming.clone();
            let accepted = Arc::clone(&self.accepted);
            Box::pin(async move {
                if let OutboundFrame::Event(event) = frame {
                    accepted.fetch_add(1, Ordering::SeqCst);
                    incoming
                        .send(Ok(InboundFrame::Ok {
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
            Arc::new(AcceptingTransport(Arc::clone(&accepted))),
            [],
        )
        .unwrap();
        let draft = EventBuilder::new().kind(20001).content("ephemeral");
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
