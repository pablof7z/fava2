//! The relay query and routing explorer's REPL: read a relay's NIP-11 document and what it
//! sends, follow a live query whose authors change, and watch a routed read choose relays.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Args, Subcommand};
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, Session, live_author_request,
    subscribe_on, wait_for_records, wait_until,
};
use e2e_support::MemoryPublicationStore;
use fava::{Demand, Fava, Scope, Sources, Subscription, Update};
use fava_event_model::EventRecord;
use fava_event_store::{EventCache, EventStore};
use fava_event_store_sqlite::SqliteStoreBackend;
use fava_follows::follows;
use fava_live::{Live, Value};
use fava_relay::ReqState;
use fava_router_fallback::Fallback;
use fava_router_outbox::{Outbox, OutboxConfig};
use fava_routing::Routers;
use fava_transport_websocket::WebSocketTransport;
use nostr::prelude::{
    EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl, SecretKey, Tag,
    Timestamp,
};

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
    /// Signs as `--as`, publishes to one relay, then reads that relay back:
    /// `{ event_id, published }`.
    Publish(EventPublish),
}

#[derive(Args)]
struct EventPublish {
    content: String,
    #[arg(long)]
    kind: u16,
    #[arg(long = "as")]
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
            builder = builder.custom_created_at(Timestamp::from_secs(created_at));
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
        let event = scoped.sign(builder).map_err(|error| fail(&error))?;
        let event_id = event.id;
        scoped
            .publish(EventRecord::new(Arc::new(event.into()), BTreeMap::new()))
            .map_err(|error| fail(&error))?;
        let relay = publish.relay;
        let received = subscribe_on(&fava, relay.clone(), Filter::new().id(event_id));
        let mut records = received.records();
        wait_for_records(&received, &mut records, |records, _| {
            records
                .iter()
                .any(|record| record.event().id == event_id && observed_on(record, &relay))
        })
        .await?;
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

    /// Routes reads through Outbox, whose lists come from the indexer, then Fallback.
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

    fn event_cache() -> Result<Option<Arc<dyn EventCache>>, Box<dyn Error>> {
        let path = std::env::temp_dir().join(format!(
            "fava2-relay-query-routing-explorer-{}-{}.db",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos(),
        ));
        Ok(Some(Arc::new(EventStore::new(SqliteStoreBackend::open(
            path,
        )?))))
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

/// A relay read is proof only when Fava recorded that relay's accepted occurrence.
fn observed_on(record: &EventRecord, relay: &RelayUrl) -> bool {
    matches!(record.relays().get(relay), Some(Some(_)))
}

/// The relays the cache saw each of `ids` on.
fn occurrences(record: &EventRecord) -> BTreeSet<RelayUrl> {
    record
        .relays()
        .iter()
        .filter_map(|(relay, observed)| observed.map(|_| relay.clone()))
        .collect()
}

/// Events as `{ id, created_at, occurrences }`, each with the relays the cache saw it on.
fn listed<'a>(records: impl IntoIterator<Item = &'a EventRecord>) -> Output {
    let mut records: Vec<_> = records.into_iter().collect();
    records.sort_by_key(|record| (record.event().created_at, record.event().id));
    Output::List(
        records
            .into_iter()
            .map(|record| {
                let event = record.event();
                let relays = occurrences(record);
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

fn event_ids(records: &[EventRecord]) -> BTreeSet<EventId> {
    records.iter().map(EventRecord::id).collect()
}

fn demand_replies(subscription: &Subscription) -> Vec<(RelayUrl, &'static str)> {
    subscription
        .demands()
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
        #[arg(long)]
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
                let mut document = fava.relay(relay.clone(), None).nip11();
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
                let sent = subscribe_on(&fava, relay.clone(), filter);
                let mut records = sent.records();
                let level = wait_for_records(&sent, &mut records, |_, _| true).await?;
                let shown: Vec<_> = level
                    .value()
                    .iter()
                    .filter(|record| observed_on(record, &relay))
                    .collect();
                Ok(Output::record([
                    ("relay", (&relay).into()),
                    ("count", (shown.len() as u64).into()),
                    ("events", listed(shown)),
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
    /// The author's secret key.
    #[arg(long)]
    secret_key: SecretKey,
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
        let seeder = Fava::new(
            MemoryPublicationStore::new(),
            None,
            Arc::new(WebSocketTransport::new()),
        )
        .map_err(|error| fail(&error))?;
        self.run_with_fava(seeder).await
    }

    async fn run_with_fava(self, seeder: Fava) -> Result<Output, CommandError> {
        let result = async {
            let mut builder = EventBuilder::new(Kind::from(self.kind), self.content);
            if !self.tags.is_empty() {
                for row in self.tags.split(|word| word == ";") {
                    builder = builder.tag(Tag::parse(row).map_err(|error| fail(&error))?);
                }
            }
            if let Some(seconds) = self.created_at {
                builder = builder.custom_created_at(Timestamp::from_secs(seconds));
            }
            let event = builder
                .finalize(&Keys::new(self.secret_key))
                .map_err(|error| fail(&error))?;
            let scoped = seeder.scoped(Scope {
                sources: Sources {
                    exclusive_relays: Update::set(Some(BTreeSet::from([self.relay.clone()]))),
                    ..Default::default()
                },
                ..Default::default()
            });
            let event_id = event.id;
            scoped
                .publish(EventRecord::new(Arc::new(event.into()), BTreeMap::new()))
                .map_err(|error| fail(&error))?;
            let relay = self.relay;
            let received = subscribe_on(&seeder, relay.clone(), Filter::new().id(event_id));
            let mut records = received.records();
            wait_for_records(&received, &mut records, |records, _| {
                records
                    .iter()
                    .any(|record| record.event().id == event_id && observed_on(record, &relay))
            })
            .await?;
            Ok(Output::record([("event_id", event_id.into())]))
        }
        .await;
        seeder.shutdown().await;
        result
    }
}

/// A live query kept across lines, with the author it lets a script change.
struct Query {
    subscription: Subscription,
    relay: RelayUrl,
    author: Value<PublicKey>,
}

/// The reads the session keeps across lines.
#[derive(Default)]
struct Reads {
    queries: Vec<Query>,
    routes: Vec<Subscription>,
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
        author: PublicKey,
    },
}

#[derive(Args)]
struct Open {
    /// The relay to ask, and only it.
    #[arg(long)]
    relay: RelayUrl,
    /// An author that never changes.
    #[arg(long)]
    direct: PublicKey,
    /// The author `/query author` changes; starts as this key.
    #[arg(long = "live")]
    live_author: PublicKey,
    /// The key whose kind-3 follow list names more authors.
    #[arg(long)]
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
                let subscription = scope.subscribe(live_author_request(Kind::TextNote, authors));
                let queries = &mut session.state::<Reads>().queries;
                queries.push(Query {
                    subscription,
                    relay,
                    author,
                });
                Ok(Output::record([("query", (queries.len() as u64).into())]))
            }
            Self::Wait {
                query: number,
                events,
            } => {
                let expected: BTreeSet<EventId> = events.into_iter().collect();
                query(session, number)?;
                let Query {
                    subscription,
                    relay,
                    ..
                } = &mut session.state::<Reads>().queries[number - 1];
                let relay = relay.clone();
                let mut records = subscription.records();
                let level = wait_for_records(subscription, &mut records, |records, _| {
                    event_ids(
                        &records
                            .iter()
                            .filter(|record| observed_on(record, &relay))
                            .cloned()
                            .collect::<Vec<_>>(),
                    ) == expected
                })
                .await?;
                let shown: Vec<_> = level
                    .value()
                    .iter()
                    .filter(|record| observed_on(record, &relay))
                    .collect();
                Ok(Output::record([
                    ("query", (number as u64).into()),
                    ("events", listed(shown)),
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
    demand_relays(subscription.demands().snapshot().as_ref())
}

fn demand_relays(demands: &[Demand]) -> BTreeSet<RelayUrl> {
    demands.iter().map(|demand| demand.relay.clone()).collect()
}

impl RouteCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let fava = session.fava().clone();
        match self {
            Self::Open { author } => {
                let subscription = fava
                    .default()
                    .subscribe(Filter::new().kind(Kind::TextNote).author(author));
                // Routers answer from memory when the route opens: the first relays asked are
                // the ones covering the author before any discovery answered.
                let asked = asked_relays(&subscription);
                if asked.is_empty() {
                    return Err(CommandError::new("the route selected no relay"));
                }
                let routes = &mut session.state::<Reads>().routes;
                routes.push(subscription);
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
                let asked: BTreeSet<RelayUrl> = asked.into_iter().collect();
                let expected: BTreeSet<EventId> = events.into_iter().collect();
                let subscription = route
                    .checked_sub(1)
                    .and_then(|index| session.state::<Reads>().routes.get(index))
                    .ok_or_else(|| CommandError::new(format!("no route {route}")))?;
                let mut records = subscription.records();
                let level = wait_for_records(subscription, &mut records, |records, demands| {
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
                    ("events", listed(level.value().iter())),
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
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use e2e_support::MemoryPublicationStore;
    use fava::{Fava, Scope, Sources};
    use fava_event_model::{Event, Names, Supporting};
    use fava_event_store::{EventCache, EventStore, StoreBackend};
    use fava_event_store_sqlite::{SqliteStoreBackend, SqliteStoreError};
    use fava_relay::{
        BoxFuture, InboundFrame, OutboundFrame, Transport, TransportError, TransportSession,
        TransportWriter,
    };
    use nostr::prelude::{EventBuilder, FinalizeEvent, Keys, RelayUrl};
    use tokio::sync::{mpsc, oneshot, watch};

    use super::*;

    #[derive(Clone)]
    struct SeedTransport {
        connects: mpsc::UnboundedSender<oneshot::Sender<TransportSession>>,
    }

    impl Transport for SeedTransport {
        fn connect(&self, _: RelayUrl) -> BoxFuture<Result<TransportSession, TransportError>> {
            let connects = self.connects.clone();
            Box::pin(async move {
                let (session, received) = oneshot::channel();
                connects
                    .send(session)
                    .map_err(|_| TransportError::new("seed test transport stopped"))?;
                received
                    .await
                    .map_err(|_| TransportError::new("seed test connection refused"))
            })
        }

        fn document(
            &self,
            _: RelayUrl,
        ) -> BoxFuture<Result<Option<serde_json::Value>, TransportError>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct SeedWriter(mpsc::UnboundedSender<OutboundFrame>);

    impl TransportWriter for SeedWriter {
        fn write(&self, frame: OutboundFrame) -> BoxFuture<Result<(), TransportError>> {
            let sent = self.0.send(frame);
            Box::pin(
                async move { sent.map_err(|_| TransportError::new("seed test connection closed")) },
            )
        }
    }

    #[derive(Clone, Copy)]
    enum SeedReply {
        Eose,
        Closed,
    }

    #[derive(Clone)]
    struct SignalingSqlite {
        inner: SqliteStoreBackend,
        writes: watch::Sender<u64>,
    }

    impl StoreBackend for SignalingSqlite {
        type Error = SqliteStoreError;

        fn write(&self, records: &[EventRecord]) -> Result<(), Self::Error> {
            self.inner.write(records)?;
            self.writes.send_modify(|writes| *writes += 1);
            Ok(())
        }

        fn read(&self, filters: &[Filter]) -> Result<Vec<EventRecord>, Self::Error> {
            self.inner.read(filters)
        }

        fn read_named(&self, names: &Names) -> Result<Supporting, Self::Error> {
            self.inner.read_named(names)
        }

        fn count(&self) -> Result<u64, Self::Error> {
            self.inner.count()
        }

        fn contains(&self, id: &EventId) -> Result<bool, Self::Error> {
            self.inner.contains(id)
        }

        fn remove(&self, ids: &BTreeSet<EventId>) -> Result<(), Self::Error> {
            self.inner.remove(ids)
        }
    }

    async fn run_seed_with_gated_shutdown(reply: SeedReply) -> Result<Output, CommandError> {
        let (connects, mut awaiting_connection) = mpsc::unbounded_channel();
        let fava = Fava::new(
            MemoryPublicationStore::new(),
            None,
            Arc::new(SeedTransport { connects }),
        )
        .unwrap();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let retained = subscribe_on(&fava, relay.clone(), Filter::new().kind(Kind::Metadata));
        let retained_records = retained.records();
        let mut retained_changes = retained_records.changes();

        let session = tokio::time::timeout(Duration::from_secs(1), awaiting_connection.recv())
            .await
            .unwrap()
            .unwrap();
        let (written, mut outbound) = mpsc::unbounded_channel();
        let (incoming, received) = mpsc::channel(8);
        let (completion_started, started) = oneshot::channel();
        let (release_completion, completion) = oneshot::channel();
        assert!(
            session
                .send(TransportSession {
                    writer: Arc::new(SeedWriter(written)),
                    incoming: received,
                    completion: Box::pin(async move {
                        let _ = completion_started.send(());
                        let _ = completion.await;
                    }),
                })
                .is_ok(),
            "seed test relay dropped the connection"
        );
        let retained_id = match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
            .await
            .unwrap()
            .unwrap()
        {
            OutboundFrame::Req {
                subscription_id, ..
            } => subscription_id,
            frame => panic!("expected retained query request, got {frame:?}"),
        };
        incoming
            .send(Ok(InboundFrame::Eose {
                subscription_id: retained_id,
            }))
            .await
            .unwrap();

        let seed = Seed {
            content: "seeded".into(),
            kind: Kind::TextNote.as_u16(),
            secret_key: Keys::generate().secret_key().clone(),
            relay,
            created_at: None,
            tags: Vec::new(),
        };
        let task = tokio::spawn(seed.run_with_fava(fava));
        let mut answered_event = false;
        let mut answered_query = false;
        while !answered_event || !answered_query {
            match tokio::time::timeout(Duration::from_secs(1), outbound.recv())
                .await
                .unwrap()
                .unwrap()
            {
                OutboundFrame::Event(event) => {
                    incoming
                        .send(Ok(InboundFrame::Ok {
                            event_id: event.id,
                            accepted: true,
                            message: Some("stored".into()),
                        }))
                        .await
                        .unwrap();
                    answered_event = true;
                }
                OutboundFrame::Req {
                    subscription_id, ..
                } => {
                    let frame = match reply {
                        SeedReply::Eose => InboundFrame::Eose { subscription_id },
                        SeedReply::Closed => InboundFrame::Closed {
                            subscription_id,
                            message: "rejected".into(),
                        },
                    };
                    incoming.send(Ok(frame)).await.unwrap();
                    answered_query = true;
                }
                OutboundFrame::Close { .. } => {}
            }
        }

        tokio::time::timeout(Duration::from_secs(1), async {
            while retained_changes.changed().await.is_ok() {}
        })
        .await
        .expect("seed shutdown closes retained subscriptions");
        tokio::time::timeout(Duration::from_secs(1), started)
            .await
            .expect("transport completion started")
            .unwrap();
        assert!(
            !task.is_finished(),
            "seed returned before physical transport completion"
        );
        release_completion.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("seed shutdown joined the transport")
            .unwrap()
    }

    #[tokio::test]
    async fn seed_awaits_its_fava_shutdown_after_success() {
        assert!(run_seed_with_gated_shutdown(SeedReply::Eose).await.is_ok());
    }

    #[tokio::test]
    async fn seed_awaits_its_fava_shutdown_after_query_failure() {
        let error = run_seed_with_gated_shutdown(SeedReply::Closed)
            .await
            .unwrap_err();
        assert_eq!(
            error.message(),
            "wss://relay.example closed the query: rejected"
        );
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
        let keys = Keys::generate();
        let relay = RelayUrl::parse("wss://relay.example").unwrap();
        let event: Event = EventBuilder::new(Kind::TextNote, "cached")
            .finalize(&keys)
            .unwrap()
            .into();
        let id = event.id;
        let record = EventRecord::new(
            Arc::new(event),
            BTreeMap::from([(relay.clone(), Some(Timestamp::from_secs(7)))]),
        );

        cache.persist(vec![record], BTreeSet::new());
        tokio::time::timeout(Duration::from_secs(1), write_changes.changed())
            .await
            .expect("physical SQLite write completed")
            .expect("write signal remains open");

        let physical = cache.read(&[Filter::new().id(id)]).records;
        assert!(matches!(
            physical.as_slice(),
            [record] if record.id() == id && matches!(record.relays().get(&relay), Some(Some(_)))
        ));

        let fava = Fava::new(
            MemoryPublicationStore::new(),
            Some(Arc::new(cache)),
            Arc::new(WebSocketTransport::new()),
        )
        .unwrap();
        assert_eq!(fava.default().query(&[Filter::new().id(id)]).len(), 1);
        assert!(
            fava.scoped(Scope {
                sources: Sources {
                    cache: Some(false),
                    ..Default::default()
                },
                ..Default::default()
            })
            .query(&[Filter::new().id(id)])
            .is_empty()
        );
    }
}
