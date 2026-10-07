//! The publications REPL: publish to fixed relays or let routers choose, then read what
//! each relay answered, whether the publication ended, and the route that chose the relays.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Subcommand;
use e2e_repl::{AccountCommand, CommandError, Commands, KeyCommand, Output, Session, wait_until};
use fava::{Fava, LiveFilter, Request, Scope, Sent, Sources, Update};
use fava_live::Live;
use fava_publications::{Publication, PublicationState};
use fava_routing::{
    Destination, Route, RouteRequest, Router, RouterObservation, RouterWork, Routers,
};
use nostr::prelude::{EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl};
use tokio::io::{AsyncBufReadExt, BufReader};

/// The kind of the events that name a relay for the routers to add.
const ROUTE_CONTROL_KIND: Kind = Kind::Custom(30_078);

#[derive(Subcommand)]
enum ProgressApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Publications: publish, wait, read.
    #[command(subcommand)]
    Publication(PublicationCommand),
    /// The route a publication kept.
    Route {
        /// The number `/publication publish` returned.
        publication: u64,
        /// Wait until the route's destinations are exactly these relays.
        #[arg(long = "destination")]
        destinations: Vec<RelayUrl>,
        /// Wait until the route's revision is above this one.
        #[arg(long)]
        after: Option<u64>,
    },
    /// A relay's connection.
    #[command(subcommand)]
    Relay(RelayCommand),
    /// The silent relay fixture's receipt side channel.
    #[command(subcommand)]
    Silence(SilenceCommand),
}

impl Commands for ProgressApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Publication(command) => command.run(session).await,
            Self::Route {
                publication,
                destinations,
                after,
            } => route(session, publication, destinations, after).await,
            Self::Relay(command) => command.run(session).await,
            Self::Silence(command) => command.run().await,
        }
    }

    /// Installs the router every publication without named relays goes through.
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        let router = ExpandingRouter::new(
            &fava,
            fixture_url("FAVA_E2E_INDEXER_URL")?,
            [
                fixture_url("FAVA_E2E_ACCEPT_URL")?,
                fixture_url("FAVA_E2E_REFUSE_URL")?,
            ],
        )?;
        Ok(fava.routers(move |_| Routers::new().with(router)))
    }
}

fn fixture_url(name: &str) -> Result<RelayUrl, Box<dyn Error>> {
    Ok(std::env::var(name)
        .map_err(|_| io::Error::other(format!("{name} must name a fixture relay")))?
        .parse()?)
}

#[derive(Subcommand)]
enum PublicationCommand {
    /// Publishes an event of a kind as the current account (or `--as`) without
    /// waiting, and keeps the publication: `{ publication, event_id, routed }`.
    /// `--fixed` sends only to the `--relay`s named, and none is refused; without
    /// it the routers choose the relays.
    Publish {
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// Publish as this account instead of the current one.
        #[arg(long = "as")]
        account: Option<PublicKey>,
        /// Send only to the named relays.
        #[arg(long)]
        fixed: bool,
        /// A relay to send to.
        #[arg(long = "relay", requires = "fixed")]
        relays: Vec<RelayUrl>,
    },
    /// Waits until every condition given holds, then shows the publication.
    Wait {
        /// The number `/publication publish` returned.
        publication: u64,
        /// The event carries a valid signature.
        #[arg(long)]
        signed: bool,
        /// The publication has ended.
        #[arg(long)]
        terminal: bool,
        /// The publication is published: its done-when rule holds.
        #[arg(long)]
        published: bool,
        /// The relay is one of its destinations.
        #[arg(long = "destination")]
        destinations: Vec<RelayUrl>,
        /// The relay accepted it.
        #[arg(long = "accepted")]
        accepted: Vec<RelayUrl>,
        /// The relay refused it.
        #[arg(long = "refused")]
        refused: Vec<RelayUrl>,
    },
    /// Shows the publication as it is now; `--relay` adds that relay's answer.
    Show {
        /// The number `/publication publish` returned.
        publication: u64,
        /// The relay whose answer is added: `answer` is Accepted, Refused,
        /// Unanswered, or null when it is no destination.
        #[arg(long)]
        relay: Option<RelayUrl>,
    },
    /// Fails if the publication changes within the time, else shows it. A
    /// deadline of this command, not the publication's completion.
    Idle {
        /// The number `/publication publish` returned.
        publication: u64,
        /// How long it must stay unchanged, in milliseconds.
        #[arg(long)]
        ms: u64,
    },
    /// How many publications the app retains: `{ count }`.
    Count,
}

/// A publication kept across lines, and the route it had when it was made.
struct KeptPublication {
    publication: Publication,
    route: Option<Route>,
}

/// The publications kept, by number.
#[derive(Default)]
struct Kept {
    by_number: BTreeMap<u64, KeptPublication>,
    last: u64,
}

impl Kept {
    fn get(&self, number: u64) -> Result<&KeptPublication, CommandError> {
        self.by_number
            .get(&number)
            .ok_or_else(|| CommandError::new(format!("no publication {number}")))
    }
}

fn answer_name(answer: Option<&Sent>) -> &'static str {
    match answer {
        None => "Unanswered",
        Some(Sent::Accepted { .. }) => "Accepted",
        Some(Sent::Refused { .. }) => "Refused",
    }
}

/// The publication as it is: `route` is whether it still retains a route, which
/// it releases once its routers finished.
fn state_output(number: u64, state: &PublicationState, publication: &Publication) -> Output {
    Output::record([
        ("publication", number.into()),
        ("event_id", state.event().id.into()),
        ("signed", state.event().verify_signature().into()),
        ("terminal", state.is_terminal().into()),
        ("published", state.published().into()),
        ("routing", state.routing().into()),
        ("route", publication.route().is_some().into()),
        (
            "destination_count",
            (state.destinations().count() as u64).into(),
        ),
        (
            "destinations",
            Output::List(state.destinations().map(Into::into).collect()),
        ),
    ])
}

/// Waits on the publication's own change signal until `done` holds; a publication
/// that failed stops the wait.
async fn wait_publication(
    publication: &Publication,
    done: impl Fn(&PublicationState) -> bool,
) -> Result<PublicationState, CommandError> {
    loop {
        let state = publication
            .current()
            .ok_or_else(|| CommandError::new("the publication disappeared"))?;
        if let Some(error) = state.error() {
            return Err(CommandError::from_error(error));
        }
        if done(&state) {
            return Ok(state);
        }
        if !publication.changed().await {
            return Err(CommandError::new("the publication observation closed"));
        }
    }
}

impl PublicationCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Publish {
                content,
                kind,
                account,
                fixed,
                relays,
            } => {
                let scope = Scope {
                    account: account.map_or(Update::Inherit, |account| Update::set(Some(account))),
                    sources: Sources {
                        exclusive_relays: if fixed {
                            Update::set(Some(relays.into_iter().collect()))
                        } else {
                            Update::Inherit
                        },
                        ..Sources::default()
                    },
                };
                let publication = session
                    .fava()
                    .scoped(scope)
                    .publish(EventBuilder::new(Kind::from(kind), content))
                    .map_err(|error| CommandError::from_error(&error))?;
                let event_id = publication
                    .current()
                    .ok_or_else(|| CommandError::new("the publication disappeared"))?
                    .event()
                    .id;
                let route = publication.route();
                let routed = route.is_some();
                let kept = session.state::<Kept>();
                kept.last += 1;
                kept.by_number
                    .insert(kept.last, KeptPublication { publication, route });
                Ok(Output::record([
                    ("publication", kept.last.into()),
                    ("event_id", event_id.into()),
                    ("routed", routed.into()),
                ]))
            }
            Self::Wait {
                publication,
                signed,
                terminal,
                published,
                destinations,
                accepted,
                refused,
            } => {
                let kept = session.state::<Kept>().get(publication)?;
                let state = wait_publication(&kept.publication, |state| {
                    (!signed || state.event().verify_signature())
                        && (!terminal || state.is_terminal())
                        && (!published || state.published())
                        && destinations
                            .iter()
                            .all(|relay| state.destinations().any(|known| known == relay))
                        && accepted
                            .iter()
                            .all(|relay| matches!(state.answer(relay), Some(Sent::Accepted { .. })))
                        && refused
                            .iter()
                            .all(|relay| matches!(state.answer(relay), Some(Sent::Refused { .. })))
                })
                .await?;
                Ok(state_output(publication, &state, &kept.publication))
            }
            Self::Show { publication, relay } => {
                let kept = session.state::<Kept>().get(publication)?;
                let state = kept
                    .publication
                    .current()
                    .ok_or_else(|| CommandError::new("the publication disappeared"))?;
                let mut output = state_output(publication, &state, &kept.publication);
                if let (Some(relay), Output::Record(fields)) = (relay, &mut output) {
                    let is_destination = state.destinations().any(|known| known == &relay);
                    let answer = state.answer(&relay);
                    fields.push((
                        "answer".to_owned(),
                        is_destination.then(|| answer_name(answer)).into(),
                    ));
                    fields.push((
                        "message".to_owned(),
                        answer
                            .map(|sent| match sent {
                                Sent::Accepted { message } | Sent::Refused { message } => {
                                    message.as_str()
                                }
                            })
                            .into(),
                    ));
                }
                Ok(output)
            }
            Self::Idle { publication, ms } => {
                let id = session.state::<Kept>().get(publication)?.publication.id();
                // A new handle reports only changes from now on.
                let observer = session
                    .fava()
                    .publication(id)
                    .ok_or_else(|| CommandError::new("the publication is unknown"))?;
                if tokio::time::timeout(Duration::from_millis(ms), observer.changed())
                    .await
                    .is_ok()
                {
                    return Err(CommandError::new(format!(
                        "the publication changed within {ms} ms"
                    )));
                }
                let kept = session.state::<Kept>().get(publication)?;
                let state = observer
                    .current()
                    .ok_or_else(|| CommandError::new("the publication disappeared"))?;
                Ok(state_output(publication, &state, &kept.publication))
            }
            Self::Count => Ok(Output::record([(
                "count",
                (session.fava().publications().publications().count() as u64).into(),
            )])),
        }
    }
}

/// Waits until the route matches, then returns it: `{ revision, finished, destinations }`.
async fn route(
    session: &mut Session,
    publication: u64,
    destinations: Vec<RelayUrl>,
    after: Option<u64>,
) -> Result<Output, CommandError> {
    let kept = session.state::<Kept>().get(publication)?;
    let route = kept
        .route
        .as_ref()
        .ok_or_else(|| CommandError::new("the publication made no route"))?;
    let wanted: BTreeSet<RelayUrl> = destinations.into_iter().collect();
    let mut live = route.live();
    let level = wait_until(&mut live, |state| {
        let named: BTreeSet<RelayUrl> = state
            .destinations()
            .iter()
            .map(|destination| destination.relay().clone())
            .collect();
        Ok((wanted.is_empty() || named == wanted)
            && after.is_none_or(|revision| state.revision().get() > revision))
    })
    .await?;
    let state = level.value();
    Ok(Output::record([
        ("revision", state.revision().get().into()),
        ("finished", state.finished().into()),
        (
            "destinations",
            Output::List(
                state
                    .destinations()
                    .iter()
                    .map(|destination| destination.relay().into())
                    .collect(),
            ),
        ),
    ]))
}

#[derive(Subcommand)]
enum RelayCommand {
    /// Waits, within the time, until the relay's connection has ended this many
    /// times: `{ connections_ended }`. The failure fixture ends a connection
    /// right after it reads an EVENT and otherwise only after two seconds, so
    /// two ended within 1500 ms each carried the event.
    Drops {
        /// The relay.
        relay: RelayUrl,
        /// How many connections must have ended.
        #[arg(long)]
        count: u64,
        /// The time to wait, in milliseconds.
        #[arg(long)]
        within_ms: u64,
    },
}

impl RelayCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Drops {
                relay,
                count,
                within_ms,
            } => {
                // The pool shares one relay per `(URL, required account)` pair; this
                // unscoped lookup retrieves the relay a send without an account uses.
                let relay = session.fava().relays().relay(relay, None);
                let mut connected = relay.connected();
                let probe = connected.clone();
                // Each connection sets `connected` true, then false when it ends.
                let ended = |probe: &Live<bool>| probe.revision() / 2;
                tokio::time::timeout(
                    Duration::from_millis(within_ms),
                    wait_until(&mut connected, |_| Ok(ended(&probe) >= count)),
                )
                .await
                .map_err(|_| {
                    CommandError::new(format!(
                        "{} connections ended, fewer than {count} within {within_ms} ms",
                        ended(&probe)
                    ))
                })??;
                Ok(Output::record([(
                    "connections_ended",
                    ended(&probe).into(),
                )]))
            }
        }
    }
}

#[derive(Subcommand)]
enum SilenceCommand {
    /// Waits until the silent relay fixture reports it read this event, on the
    /// receipt socket `FAVA_E2E_SILENCE_RECEIPT_SOCKET`. The report is the
    /// fixture's observation, never a relay answer.
    Witness {
        /// The event the silent relay must have read.
        event: EventId,
    },
}

impl SilenceCommand {
    async fn run(self) -> Result<Output, CommandError> {
        let Self::Witness { event } = self;
        let socket = std::env::var_os("FAVA_E2E_SILENCE_RECEIPT_SOCKET")
            .map(PathBuf::from)
            .ok_or_else(|| {
                CommandError::new("FAVA_E2E_SILENCE_RECEIPT_SOCKET must name the receipt socket")
            })?;
        let stream = tokio::net::UnixStream::connect(&socket)
            .await
            .map_err(|error| CommandError::new(format!("receipt socket: {error}")))?;
        let mut line = String::new();
        BufReader::new(stream)
            .read_line(&mut line)
            .await
            .map_err(|error| CommandError::new(format!("receipt socket: {error}")))?;
        if line.trim_end() != event.to_hex() {
            return Err(CommandError::new(format!(
                "the silent relay reported {:?}, expected {event}",
                line.trim_end()
            )));
        }
        Ok(Output::record([("event_id", event.into())]))
    }
}

/// Routes publications to two fixed relays plus every relay named by the
/// control events of the app's accounts on the indexer. Reads get no relays.
struct ExpandingRouter {
    /// The relays the control events name, from one subscription that asks only
    /// the indexer.
    named: Live<BTreeSet<RelayUrl>>,
    initial: [RelayUrl; 2],
}

impl ExpandingRouter {
    fn new(app: &Fava, indexer: RelayUrl, initial: [RelayUrl; 2]) -> Result<Self, Box<dyn Error>> {
        let accounts = app.accounts().live().map(|snapshot| {
            snapshot
                .accounts()
                .iter()
                .map(|account| account.public_key())
                .collect::<BTreeSet<_>>()
        });
        let named = app
            .scoped(Scope {
                sources: Sources {
                    on_relays: Some(BTreeSet::new()),
                    exclusive_relays: Update::set(Some(BTreeSet::from([indexer]))),
                    ..Sources::default()
                },
                ..Scope::default()
            })
            .subscribe(Request::new([LiveFilter::from(
                Filter::new().kind(ROUTE_CONTROL_KIND),
            )
            .authors(accounts)]))?
            .flat_map(|control| control.event().content.parse::<RelayUrl>().ok());
        Ok(Self { named, initial })
    }
}

impl Router for ExpandingRouter {
    fn open(&self, request: &RouteRequest) -> Box<dyn RouterWork> {
        let Some(publication) = request.as_publication() else {
            return Box::new(ExpandingWork {
                author: None,
                initial: Vec::new(),
                named: None,
            });
        };
        // The named relays reach `routes` from memory, and their changes
        // wake the engine.
        Box::new(ExpandingWork {
            author: Some(publication.pubkey),
            initial: self.initial.to_vec(),
            named: Some(self.named.clone()),
        })
    }
}

struct ExpandingWork {
    author: Option<PublicKey>,
    initial: Vec<RelayUrl>,
    named: Option<Live<BTreeSet<RelayUrl>>>,
}

impl RouterWork for ExpandingWork {
    fn routes(&self, _: &[Destination]) -> RouterObservation {
        let Some(author) = self.author else {
            return RouterObservation {
                destinations: Vec::new(),
                finished: true,
            };
        };
        let mut relays = self.initial.iter().cloned().collect::<BTreeSet<_>>();
        let named = self.named.as_ref().map(Live::snapshot);
        let finished = named.as_ref().is_none_or(|named| !named.is_empty());
        if let Some(named) = named {
            relays.extend(named.iter().cloned());
        }
        let destinations = relays
            .into_iter()
            .map(|relay| Destination {
                relay,
                filters: Vec::new(),
                covers: BTreeSet::from([author]),
            })
            .collect();
        RouterObservation {
            destinations,
            finished,
        }
    }

    fn changes(&self) -> Option<fava_live::Changes> {
        self.named.as_ref().map(Live::changes)
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<ProgressApp>()
}
