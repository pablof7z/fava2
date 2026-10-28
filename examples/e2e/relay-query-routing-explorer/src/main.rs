//! The relay query and routing explorer's REPL: read a relay's NIP-11 document and what it
//! sends, follow a live query whose authors change, and watch a routed read choose relays.
//!
//! The session is fava's own API, evaluated at a prompt or from a script. This app adds one
//! module of its own, `relay_query_routing_explorer`: `seed`, `sent`, `occurrences`, `query`,
//! `outbox` and `fallback`.

use std::any::Any;
use std::collections::BTreeSet;
use std::error::Error;
use std::process::ExitCode;
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use e2e_repl::{
    App, AppObject, Failure, Function, LiveView, Module, Native, Receiver, TypeBinding, Value,
    live_author_filters, params, subscribe_on, wait_for_events,
};
use e2e_support::MemoryPublicationStore;
use fava::{Fava, Scope, Signer, Subscription};
use fava_event_builder::EventBuilder;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_follows::follows;
use fava_live::{Changes, Live, Value as Settable};
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl};
use fava_router_fallback::Fallback;
use fava_router_outbox::{Outbox, OutboxConfig};
use fava_routing::Routers;
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;
use serde_json::json;

struct ExplorerApp;

/// What the app's module reaches: the session's `Fava`, and the routers installed in it.
struct Installed {
    fava: Fava,
    outbox: Outbox,
    fallback: Fallback,
}

static INSTALLED: OnceLock<Installed> = OnceLock::new();
static CACHE: OnceLock<Arc<dyn EventCache>> = OnceLock::new();

fn installed() -> Result<&'static Installed, Failure> {
    INSTALLED
        .get()
        .ok_or_else(|| Failure::repl("the session installed no routers"))
}

impl App for ExplorerApp {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_primitives(),
            e2e_repl::fava_live(),
            e2e_repl::fava_relay_pools(),
            e2e_repl::fava_relay(),
            e2e_repl::fava_publications(),
            e2e_repl::fava_router_outbox(),
            e2e_repl::fava_router_fallback(),
            explorer(),
        ]
    }

    /// Routes reads through fava-router-outbox, then fava-router-fallback, both installed
    /// empty; `outbox().add(..)` and `fallback().add(..)` give them relays.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        let outbox = Outbox::new(&fava, OutboxConfig::default());
        let fallback = Fallback::new();
        fava.routing()
            .install(Routers::new().with(outbox.clone()).with(fallback.clone()));
        let _ = INSTALLED.set(Installed {
            fava: fava.clone(),
            outbox,
            fallback,
        });
        Ok(fava)
    }

    fn event_cache() -> Result<Arc<dyn EventCache>, Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "fava2-relay-query-routing-explorer-{}-{}.db",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        ));
        let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(SqliteStoreBackend::open(path)?));
        let _ = CACHE.set(Arc::clone(&cache));
        Ok(cache)
    }
}

fn events_value(events: &[Arc<Event>]) -> Value {
    Value::List(
        events
            .iter()
            .map(|event| Value::Native(Native::Event(event.as_ref().clone())))
            .collect(),
    )
}

fn explorer() -> Module {
    Module::new("relay_query_routing_explorer")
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
                sent(relay, filters).await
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
                    occurrences_of(id).into_iter().map(Value::Text).collect(),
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
                let query = open_query(&installed()?.fava, relay, direct, live_author, viewer);
                Ok(Value::Native(Native::App(Arc::new(query))))
            },
        ))
        .function(Function::sync(
            "outbox",
            None,
            params![],
            "pub fn outbox() -> Outbox",
            "The outbox router installed in this session, which starts with no indexer.",
            |_| Ok(Value::Native(Native::Outbox(installed()?.outbox.clone()))),
        ))
        .function(Function::sync(
            "fallback",
            None,
            params![],
            "pub fn fallback() -> Fallback",
            "The fallback router installed in this session, which starts with no relay.",
            |_| Ok(Value::Native(Native::Fallback(installed()?.fallback.clone()))),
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

fn memory_cache() -> Arc<dyn EventCache> {
    Arc::new(EventStore::new(
        fava_event_store_memory::MemoryStoreBackend::new(
            std::num::NonZeroUsize::new(1000).expect("1000 is not zero"),
        ),
    ))
}

/// Signs `draft` as `signer` and publishes it to `relay` through `seeder`, then returns the
/// signed event once the relay accepted it.
async fn seed(
    seeder: &Fava,
    signer: LocalSigner,
    relay: RelayUrl,
    draft: EventBuilder,
) -> Result<Event, String> {
    let author = signer.public_key();
    let scoped = seeder.scoped(
        Scope::new()
            .with_signer(Arc::new(signer))
            .with_exclusive_relays([relay.clone()]),
    );
    let event = scoped
        .sign(
            draft
                .finalize(author)
                .map_err(|error| format!("{error:?}"))?,
        )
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
fn occurrences_of(id: EventId) -> Vec<String> {
    CACHE
        .get()
        .and_then(|cache| {
            cache
                .query(&[Filter::new().id(id)])
                .first()
                .map(|held| held.relays.iter().map(ToString::to_string).collect())
        })
        .unwrap_or_default()
}

async fn sent(relay: RelayUrl, filters: Vec<Filter>) -> Result<Value, Failure> {
    let (subscription, mut records) = subscribe_on(&installed()?.fava, relay, filters);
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
                    "occurrences": occurrences_of(event.id),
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
        e2e_repl::collect_events(&scope, live_author_filters(Kind::TEXT_NOTE, authors));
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

fn main() -> ExitCode {
    e2e_repl::run::<ExplorerApp>()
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
