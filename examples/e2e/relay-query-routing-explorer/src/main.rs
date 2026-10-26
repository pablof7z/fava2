//! The relay query and routing explorer's REPL: read a relay's NIP-11 document and what it
//! sends, follow a live query whose authors change, and watch a routed read choose relays.

use std::collections::BTreeSet;
use std::error::Error;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Subcommand};
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, Session, collect_events,
    live_author_filters, parse_public_key, subscribe_on, wait_for_events, wait_until,
};
use e2e_support::MemoryPublicationStore;
use fava::{Fava, RelayRequest, Scope, Sources, Subscription, Update};
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_follows::follows;
use fava_live::{Live, Value};
use fava_primitives::{
    Event, EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl, Tag, Timestamp, decode_nsec,
};
use fava_relay::ReqState;
use fava_router_fallback::Fallback;
use fava_router_outbox::{Outbox, OutboxConfig};
use fava_routing::Routers;
use fava_signer_local::LocalSigner;
use fava_transport_websocket::WebSocketTransport;

#[derive(Subcommand)]
enum ExplorerApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Events of any kind, published as and read for accounts.
    #[command(subcommand)]
    Event(EventCommand),
    /// A relay's NIP-11 document and what it sends.
    #[command(subcommand)]
    Relay(RelayCommand),
    /// Puts an event on a relay without the session's `Fava` learning it.
    Seed(Seed),
    /// A live query whose authors are a fixed key, a settable key and a follow list.
    #[command(subcommand)]
    Query(QueryCommand),
    /// A read the routers send to relays.
    #[command(subcommand)]
    Route(RouteCommand),
}

/// `/event` keeps the scenario's signed publish grammar on current scoped owners.
#[derive(Subcommand)]
enum EventCommand {
    /// Signs as `--as`, publishes to one relay, then waits for its acceptance:
    /// `{ event_id, published }`.
    Publish(EventPublish),
}

#[derive(Args)]
struct EventPublish {
    content: String,
    #[arg(long)]
    kind: u16,
    #[arg(long = "as", value_parser = parse_public_key)]
    account: PublicKey,
    #[arg(long = "relay")]
    relay: RelayUrl,
    #[arg(long)]
    created_at: Option<u64>,
    #[arg(long, num_args = 1.., value_name = "WORD")]
    tags: Vec<String>,
}

impl EventCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let Self::Publish(publish) = self;
        let mut builder = EventBuilder::new(Kind::from(publish.kind), publish.content);
        for row in publish.tags.split(|word| word == ";") {
            if !row.is_empty() {
                builder = builder.tag(Tag::parse(row).map_err(|error| fail(&error))?);
            }
        }
        if let Some(created_at) = publish.created_at {
            builder = builder.created_at(Timestamp::from_secs(created_at));
        }
        let scope = Scope {
            account: Update::set(Some(publish.account)),
            sources: Sources {
                exclusive_relays: Update::set(Some(BTreeSet::from([publish.relay.clone()]))),
                ..Default::default()
            },
        };
        let fava = session.fava().clone();
        let scoped = fava.scoped(scope);
        let event = scoped
            .sign(builder.finalize(publish.account))
            .await
            .map_err(|error| fail(&error))?;
        let event_id = event.id;
        let publication = scoped
            .publish(Arc::new(event))
            .map_err(|error| fail(&error))?;
        let relay = publish.relay;
        let mut progress = scoped
            .publication(publication)
            .expect("admitted publication");
        while !progress
            .snapshot()
            .record
            .accepted_relays()
            .contains(&relay)
        {
            progress.changed().await.map_err(|error| fail(&error))?;
        }
        let published = true;
        Ok(Output::record([
            ("event_id", event_id.into()),
            ("published", published.into()),
        ]))
    }
}

impl Commands for ExplorerApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
            Self::Relay(command) => command.run(session).await,
            Self::Seed(seed) => seed.run().await,
            Self::Query(command) => command.run(session).await,
            Self::Route(command) => command.run(session).await,
        }
    }

    /// Routes reads through fava-router-outbox, whose lists come from the indexer,
    /// then fava-router-fallback.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        let outbox = Outbox::new(
            &fava,
            [fixture_url("FAVA_E2E_INDEXER_URL")?],
            OutboxConfig::default(),
        );
        let fallback = Fallback::new([fixture_url("FAVA_E2E_FALLBACK_URL")?]);
        fava.routing()
            .install(Routers::new().with(outbox).with(fallback));
        Ok(fava)
    }

    fn event_cache() -> Result<Arc<dyn EventCache>, Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "fava2-relay-query-routing-explorer-{}-{}.db",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        ));
        Ok(Arc::new(EventStore::new(SqliteStoreBackend::open(path)?)))
    }
}

fn fixture_url(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    Ok(std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name a fixture relay")))?
        .parse()?)
}

fn fail(error: &impl std::fmt::Debug) -> CommandError {
    CommandError::from_error(error)
}

/// Events as `{ id, created_at, occurrences }`, each with the relays the cache saw it on.
fn listed<'a>(records: impl IntoIterator<Item = &'a Arc<Event>>, cache: &dyn EventCache) -> Output {
    let mut records: Vec<_> = records.into_iter().collect();
    records.sort_by_key(|record| (record.created_at, record.id));
    Output::List(
        records
            .into_iter()
            .map(|record| {
                let event = record;
                let relays = cache
                    .query(&[Filter::new().id(event.id)])
                    .first()
                    .map(|held| held.relays.clone())
                    .unwrap_or_default();
                Output::record([
                    ("id", event.id.into()),
                    ("created_at", event.created_at.as_secs().into()),
                    ("occurrence_count", (relays.len() as u64).into()),
                    (
                        "occurrences",
                        Output::List(relays.iter().map(Into::into).collect()),
                    ),
                ])
            })
            .collect(),
    )
}

fn event_ids(records: &[Arc<Event>]) -> BTreeSet<EventId> {
    records.iter().map(|event| event.id).collect()
}

fn demand_replies(subscription: &Subscription) -> Vec<(RelayUrl, &'static str)> {
    subscription
        .requests()
        .snapshot()
        .iter()
        .map(|demand| {
            let progress = demand.progress.snapshot();
            let name = match &progress.state {
                ReqState::Pending => "pending",
                ReqState::Active if progress.eose => "eose",
                ReqState::Active => "active",
                ReqState::Closed(_) => "closed",
            };
            (demand.relay.clone(), name)
        })
        .collect()
}

#[derive(Subcommand)]
enum RelayCommand {
    /// Waits for the relay's NIP-11 document: `{ relay, name }`.
    Document {
        /// The relay.
        relay: RelayUrl,
    },
    /// What the relay itself sends for a filter, read once it has sent EOSE:
    /// `{ relay, count, events: [{ id, created_at, occurrences }] }`.
    Sent {
        /// The relay to ask, and only it.
        relay: RelayUrl,
        /// Only this event.
        #[arg(long)]
        id: Option<EventId>,
        /// Only this kind.
        #[arg(long)]
        kind: Option<u16>,
        /// Only this author's events.
        #[arg(long, value_parser = parse_public_key)]
        author: Option<PublicKey>,
        /// Only events created within this many seconds before now.
        #[arg(long)]
        within_seconds: Option<u64>,
        /// At most this many events.
        #[arg(long)]
        limit: Option<usize>,
    },
}

impl RelayCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Document { relay } => {
                let mut document = fava.relays().relay(relay.clone(), None).nip11();
                let level = wait_until(&mut document, |state| match state {
                    None => Ok(false),
                    Some(Ok(_)) => Ok(true),
                    Some(Err(reason)) => Err(CommandError::new(format!(
                        "the NIP-11 request failed: {reason}"
                    ))),
                })
                .await?;
                let name = level
                    .value()
                    .as_ref()
                    .and_then(|state| state.as_ref().ok())
                    .and_then(|document| document.fields.get("name"))
                    .and_then(|value| value.as_str())
                    .map(str::to_owned);
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("name", name.into()),
                ]))
            }
            Self::Sent {
                relay,
                id,
                kind,
                author,
                within_seconds,
                limit,
            } => {
                let mut filter = Filter::new();
                if let Some(id) = id {
                    filter = filter.id(id);
                }
                if let Some(kind) = kind {
                    filter = filter.kind(Kind::from(kind));
                }
                if let Some(author) = author {
                    filter = filter.author(author);
                }
                if let Some(seconds) = within_seconds {
                    filter = filter.since(Timestamp::from_secs(
                        Timestamp::now().as_secs().saturating_sub(seconds),
                    ));
                }
                if let Some(limit) = limit {
                    filter = filter.limit(limit);
                }
                let (sent, mut records) = subscribe_on(&fava, relay.clone(), filter);
                let level = wait_for_events(&sent, &mut records, |_, _| true).await?;
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("count", (level.value().len() as u64).into()),
                    (
                        "events",
                        listed(level.value().iter(), session.event_cache().as_ref()),
                    ),
                ]))
            }
        }
    }
}

/// `/seed`: an event signed with a secret key and published to one relay by a `Fava` of its
/// own, which shares no cache with the session. The session's `Fava` saves every event it
/// publishes, so a routed read whose point is a cold cache needs the data put there by another
/// client.
#[derive(Args)]
struct Seed {
    /// The event content.
    content: String,
    /// The event kind.
    #[arg(long)]
    kind: u16,
    /// The author's secret key, as `nsec1...`.
    #[arg(long, value_parser = decode_nsec)]
    secret_key: [u8; 32],
    /// The relay to publish to.
    #[arg(long)]
    relay: RelayUrl,
    /// The event's creation time in seconds; the time of publishing when absent.
    #[arg(long)]
    created_at: Option<u64>,
    /// The tags: each its name then its values, tags separated by a `;` word.
    #[arg(long, num_args = 1.., value_name = "WORD")]
    tags: Vec<String>,
}

impl Seed {
    /// Publishes and returns once the relay answered: `{ event_id }`.
    async fn run(self) -> Result<Output, CommandError> {
        let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1000).unwrap(),
            ),
        ));
        let seeder = Fava::new(
            MemoryPublicationStore::new(),
            Arc::clone(&cache),
            Arc::new(WebSocketTransport::new()),
        )
        .map_err(|error| fail(&error))?;
        self.run_with_fava(seeder).await
    }

    async fn run_with_fava(self, seeder: Fava) -> Result<Output, CommandError> {
        async {
            let mut builder = EventBuilder::new(Kind::from(self.kind), self.content);
            if !self.tags.is_empty() {
                for row in self.tags.split(|word| word == ";") {
                    builder = builder.tag(Tag::parse(row).map_err(|error| fail(&error))?);
                }
            }
            if let Some(seconds) = self.created_at {
                builder = builder.created_at(Timestamp::from_secs(seconds));
            }
            let signer = LocalSigner::from_secret_bytes(self.secret_key)
                .ok_or_else(|| CommandError::new("not a valid secp256k1 secret key"))?;
            let author = seeder.accounts().add_signer(Arc::new(signer));
            let scoped = seeder.scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([self.relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            });
            let event = scoped
                .sign(builder.finalize(author))
                .await
                .map_err(|error| fail(&error))?;
            let event_id = event.id;
            let publication = scoped
                .publish(Arc::new(event))
                .map_err(|error| fail(&error))?;
            let relay = self.relay;
            let mut progress = scoped
                .publication(publication)
                .expect("admitted publication");
            while !progress
                .snapshot()
                .record
                .accepted_relays()
                .contains(&relay)
            {
                progress.changed().await.map_err(|error| fail(&error))?;
            }
            Ok(Output::record([("event_id", event_id.into())]))
        }
        .await
    }
}

/// A live query kept across lines, with the author it lets a script change.
struct Query {
    subscription: Subscription,
    events: Live<Arc<[Arc<Event>]>>,
    author: Value<PublicKey>,
}

type CollectedRead = (Subscription, Live<Arc<[Arc<Event>]>>);

/// The reads the session keeps across lines.
#[derive(Default)]
struct Reads {
    queries: Vec<Query>,
    routes: Vec<CollectedRead>,
}

#[derive(Subcommand)]
enum QueryCommand {
    /// Opens a subscription to kind-1 notes on one relay whose authors are three branches of
    /// one live set: `--direct` fixed, `--live` a value `/query author` sets, and the keys
    /// `--viewer`'s kind-3 list follows. Returns `{ query }`.
    Open(Open),
    /// Waits until the relay has sent EOSE and the notes shown are exactly the `--event`s
    /// given: `{ query, events: [{ id, created_at, occurrences }] }`.
    Wait {
        /// The number `/query open` returned.
        query: usize,
        /// A note the query must show. Repeat; none means the query shows no note.
        #[arg(long = "event")]
        events: Vec<EventId>,
    },
    /// Sets the query's `--live` author.
    Author {
        /// The number `/query open` returned.
        query: usize,
        /// The new author.
        #[arg(value_parser = parse_public_key)]
        author: PublicKey,
    },
}

#[derive(Args)]
struct Open {
    /// The relay to ask, and only it.
    #[arg(long)]
    relay: RelayUrl,
    /// An author that never changes.
    #[arg(long, value_parser = parse_public_key)]
    direct: PublicKey,
    /// The author `/query author` changes; starts as this key.
    #[arg(long = "live", value_parser = parse_public_key)]
    live_author: PublicKey,
    /// The key whose kind-3 follow list names more authors.
    #[arg(long, value_parser = parse_public_key)]
    viewer: PublicKey,
}

fn query(session: &mut Session, number: usize) -> Result<&Query, CommandError> {
    number
        .checked_sub(1)
        .and_then(|index| session.state::<Reads>().queries.get(index))
        .ok_or_else(|| CommandError::new(format!("no query {number}")))
}

impl QueryCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Open(Open {
                relay,
                direct,
                live_author,
                viewer,
            }) => {
                let scope = fava.scoped(Scope {
                    sources: Sources {
                        on_relays: Some(BTreeSet::new()),
                        exclusive_relays: Update::set(Some(BTreeSet::from([relay.clone()]))),
                        ..Sources::default()
                    },
                    ..Scope::default()
                });
                let followed = follows(&scope, Live::fixed(BTreeSet::from([viewer])));
                let author = Value::new(live_author);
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
                let queries = &mut session.state::<Reads>().queries;
                queries.push(Query {
                    subscription,
                    events,
                    author,
                });
                Ok(Output::record([("query", (queries.len() as u64).into())]))
            }
            Self::Wait {
                query: number,
                events,
            } => {
                let cache = Arc::clone(session.event_cache());
                let expected: BTreeSet<EventId> = events.into_iter().collect();
                query(session, number)?;
                let Query {
                    subscription,
                    events,
                    ..
                } = &mut session.state::<Reads>().queries[number - 1];
                let level = wait_for_events(subscription, events, |records, _| {
                    event_ids(records) == expected
                })
                .await?;
                Ok(Output::record([
                    ("query", (number as u64).into()),
                    ("events", listed(level.value().iter(), cache.as_ref())),
                ]))
            }
            Self::Author {
                query: number,
                author,
            } => {
                query(session, number)?
                    .author
                    .set(author)
                    .map_err(|error| fail(&error))?;
                Ok(Output::record([("query", (number as u64).into())]))
            }
        }
    }
}

#[derive(Subcommand)]
enum RouteCommand {
    /// Reads one author's kind-1 notes with no relay named, so the routers choose, and
    /// returns the relays first asked, once the route has any: `{ route, asked }`.
    Open {
        /// The author.
        #[arg(value_parser = parse_public_key)]
        author: PublicKey,
    },
    /// Waits until the relays asked are exactly the `--asked` ones, every relay sent EOSE and
    /// the notes shown are exactly the `--event`s given: `{ route, asked, replies, events }`.
    Wait {
        /// The number `/route open` returned.
        route: usize,
        /// A relay the route must ask. Repeat.
        #[arg(long = "asked", required = true)]
        asked: Vec<RelayUrl>,
        /// A note the route must show. Repeat.
        #[arg(long = "event")]
        events: Vec<EventId>,
    },
}

fn asked_relays(subscription: &Subscription) -> BTreeSet<RelayUrl> {
    demand_relays(subscription.requests().snapshot().as_ref())
}

fn demand_relays(demands: &[RelayRequest]) -> BTreeSet<RelayUrl> {
    demands.iter().map(|demand| demand.relay.clone()).collect()
}

impl RouteCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Open { author } => {
                let (subscription, events) = collect_events(
                    &fava.default(),
                    Filter::new().kind(Kind::TEXT_NOTE).author(author),
                );
                // Routers answer from memory when the route opens: the first relays asked are
                // the ones covering the author before any discovery answered.
                let asked = asked_relays(&subscription);
                if asked.is_empty() {
                    return Err(CommandError::new("the route selected no relay"));
                }
                let routes = &mut session.state::<Reads>().routes;
                routes.push((subscription, events));
                Ok(Output::record([
                    ("route", (routes.len() as u64).into()),
                    ("asked_count", (asked.len() as u64).into()),
                    (
                        "asked",
                        Output::List(asked.iter().map(Into::into).collect()),
                    ),
                ]))
            }
            Self::Wait {
                route,
                asked,
                events,
            } => {
                let cache = Arc::clone(session.event_cache());
                let asked: BTreeSet<RelayUrl> = asked.into_iter().collect();
                let expected: BTreeSet<EventId> = events.into_iter().collect();
                let (subscription, mut records) = route
                    .checked_sub(1)
                    .and_then(|index| session.state::<Reads>().routes.get(index))
                    .map(|(subscription, events)| (subscription, events.clone()))
                    .ok_or_else(|| CommandError::new(format!("no route {route}")))?;
                let level = wait_for_events(subscription, &mut records, |records, demands| {
                    demand_relays(demands) == asked && event_ids(records) == expected
                })
                .await?;
                Ok(Output::record([
                    ("route", (route as u64).into()),
                    (
                        "asked",
                        Output::List(asked.iter().map(Into::into).collect()),
                    ),
                    (
                        "replies",
                        Output::List(
                            demand_replies(subscription)
                                .into_iter()
                                .map(|(relay, reply)| {
                                    Output::record([
                                        ("relay", (&relay).into()),
                                        ("reply", reply.into()),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("events", listed(level.value().iter(), cache.as_ref())),
                ]))
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<ExplorerApp>()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use e2e_support::MemoryPublicationStore;
    use fava::Fava;
    use fava_event_model::{CoordinateState, EventChange, EventWithRelays};
    use fava_event_store::{EventCache, EventStore, StoreBackend};
    use fava_event_store_sqlite::{SqliteStoreBackend, SqliteStoreError};
    use fava_primitives::{Coordinate, Event, PublicKey, RelayUrl};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use fava_test_support::TestAccount;
    use tokio::sync::{mpsc, watch};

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
    async fn ephemeral_seed_completes_on_actual_acceptance_without_cached_metadata() {
        let cache: Arc<dyn EventCache> = Arc::new(EventStore::new(
            fava_event_store_memory::MemoryStoreBackend::new(
                std::num::NonZeroUsize::new(1).unwrap(),
            ),
        ));
        let accepted = Arc::new(AtomicUsize::new(0));
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            Arc::clone(&cache),
            Arc::new(AcceptingTransport(Arc::clone(&accepted))),
        )
        .unwrap();
        let seed = Seed {
            content: "ephemeral".into(),
            kind: 20001,
            secret_key: LocalSigner::generate().secret_bytes(),
            relay: RelayUrl::parse("wss://relay.example").unwrap(),
            created_at: None,
            tags: Vec::new(),
        };
        tokio::time::timeout(Duration::from_secs(1), seed.run_with_fava(fava))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        assert!(cache.query(&[Filter::new()]).is_empty());
    }

    #[derive(Clone)]
    struct SignalingSqlite {
        inner: SqliteStoreBackend,
        writes: watch::Sender<u64>,
    }

    impl StoreBackend for SignalingSqlite {
        type Error = SqliteStoreError;

        fn write(&self, change: &EventChange) -> Result<(), Self::Error> {
            self.inner.write(change)?;
            self.writes.send_modify(|writes| *writes += 1);
            Ok(())
        }

        fn stop(
            &self,
            stopped: &Event,
            restored: Option<&EventWithRelays>,
        ) -> Result<(), Self::Error> {
            self.inner.stop(stopped, restored)
        }

        fn read(&self, filters: &[Filter]) -> Result<Vec<EventWithRelays>, Self::Error> {
            self.inner.read(filters)
        }

        fn latest(&self, coordinate: &Coordinate) -> Result<CoordinateState, Self::Error> {
            self.inner.latest(coordinate)
        }

        fn is_deleted(&self, id: &EventId, author: &PublicKey) -> Result<bool, Self::Error> {
            self.inner.is_deleted(id, author)
        }

        fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
            self.inner.contains(id)
        }
    }

    #[tokio::test]
    async fn sqlite_cache_persists_observed_records_without_enabling_cache_off_reads() {
        let path = std::env::temp_dir().join(format!(
            "fava2-relay-query-routing-explorer-cache-proof-{}-{}.db",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
        ));
        let (writes, mut write_changes) = watch::channel(0_u64);
        let cache = EventStore::new(SignalingSqlite {
            inner: SqliteStoreBackend::open(path).unwrap(),
            writes,
        });
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = TestAccount::new("author").note("cached", 1).await;
        let id = event.id;
        let record = EventWithRelays {
            event: Arc::new(event),
            relays: [relay.clone()].into(),
        };

        cache.write(&EventChange {
            event: Some(record),
            ..Default::default()
        });
        tokio::time::timeout(Duration::from_secs(1), write_changes.changed())
            .await
            .expect("physical SQLite write completed")
            .expect("write signal remains open");

        let physical = cache.query(&[Filter::new().id(id)]);
        assert!(matches!(
            physical.as_slice(),
            [record] if record.id() == id && record.relays.contains(&relay)
        ));

        let fava = Fava::new(
            MemoryPublicationStore::new(),
            Arc::new(cache),
            Arc::new(WebSocketTransport::new()),
        )
        .unwrap();
        assert_eq!(fava.default().query(&[Filter::new().id(id)]).len(), 1);
    }
}
