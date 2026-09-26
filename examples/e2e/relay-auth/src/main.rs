//! The authentication REPL: a script is the app's NIP-42 policy. Every challenge a relay
//! sends waits as a numbered prompt until a line answers it, so reads, publications and raw
//! sends can be held at the moment they wait for authentication and watched from outside.

use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::time::Duration;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, CommandError, Commands, CurrentAccount, KeyCommand, Output, Session, States,
    event_output, wait_until,
};
use fava::{EventInput, Request, Results, Scope, Sent, Source, Sources, Subscription, Update};
use fava_live::Live;
use fava_publications::Publication;
use fava_relay::{
    AuthenticationChallenge, AuthenticationDecision, AuthenticationDecisionFuture,
    AuthenticationPolicy,
};
use nostr::prelude::{
    Event, EventBuilder, EventId, Filter, FinalizeEvent, Keys, Kind, PublicKey, RelayUrl,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

#[derive(Subcommand)]
enum AuthApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// The policy's pending decisions: wait for one, answer it, watch it cancelled.
    #[command(subcommand)]
    Auth(AuthCommand),
    /// Events signed outside Accounts, by any key.
    #[command(subcommand)]
    Signed(SignedCommand),
    /// Publications kept across lines.
    #[command(subcommand)]
    Publication(PublicationCommand),
    /// Sends straight to a relay.
    #[command(subcommand)]
    Send(SendCommand),
    /// Explicit-relay reads kept across lines.
    #[command(subcommand)]
    Read(ReadCommand),
}

impl Commands for AuthApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Auth(command) => command.run(session).await,
            Self::Signed(command) => command.run(session),
            Self::Publication(command) => command.run(session).await,
            Self::Send(command) => command.run(session).await,
            Self::Read(command) => command.run(session).await,
        }
    }

    /// Every challenge waits on the `Desk` for a line to decide it.
    fn auth_policy(_: CurrentAccount, states: &mut States) -> impl AuthenticationPolicy {
        AskTheScript(states.get::<Desk>().prompts.clone())
    }
}

/// A challenge waiting for a decision.
struct Prompt {
    challenge: AuthenticationChallenge,
    answer: oneshot::Sender<AuthenticationDecision>,
}

/// The app's policy: it asks whoever runs the script, and declines if nobody can answer.
struct AskTheScript(mpsc::UnboundedSender<Prompt>);

impl AuthenticationPolicy for AskTheScript {
    fn decide(&self, challenge: AuthenticationChallenge) -> AuthenticationDecisionFuture {
        let (answer, decision) = oneshot::channel();
        let sent = self.0.send(Prompt { challenge, answer });
        Box::pin(async move {
            if sent.is_err() {
                return AuthenticationDecision::Decline;
            }
            decision.await.unwrap_or(AuthenticationDecision::Decline)
        })
    }
}

/// The prompts the policy raised, and the ones a line took to answer later, by number.
struct Desk {
    prompts: mpsc::UnboundedSender<Prompt>,
    arrivals: mpsc::UnboundedReceiver<Prompt>,
    taken: BTreeMap<u64, Prompt>,
    last: u64,
}

impl Default for Desk {
    fn default() -> Self {
        let (prompts, arrivals) = mpsc::unbounded_channel();
        Self {
            prompts,
            arrivals,
            taken: BTreeMap::new(),
            last: 0,
        }
    }
}

impl Desk {
    fn take(&mut self, prompt: Prompt) -> Output {
        self.last += 1;
        let output = Output::record([
            ("prompt", self.last.into()),
            ("relay", (&prompt.challenge.relay).into()),
            ("attempt", prompt.challenge.attempt.into()),
            ("required_account", prompt.challenge.required_account.into()),
        ]);
        self.taken.insert(self.last, prompt);
        output
    }

    fn prompt(&mut self, number: u64) -> Result<Prompt, CommandError> {
        self.taken
            .remove(&number)
            .ok_or_else(|| CommandError::new(format!("no pending prompt {number}")))
    }
}

#[derive(Subcommand)]
enum AuthCommand {
    /// Waits for the next challenge nobody has taken and takes it:
    /// `{ prompt, relay, attempt, required_account }`. The relay waits for its answer.
    Next,
    /// Answers a prompt: authenticate as this account.
    Allow {
        /// The number `/auth next` returned.
        prompt: u64,
        /// The account that signs the AUTH.
        account: PublicKey,
    },
    /// Answers a prompt: decline.
    Decline {
        /// The number `/auth next` returned.
        prompt: u64,
    },
    /// Waits until the decision for this prompt is no longer awaited, then shows that a late
    /// answer is rejected: `{ prompt, late_answer_rejected }`.
    Cancelled {
        /// The number `/auth next` returned.
        prompt: u64,
    },
    /// Whether no challenge is waiting to be taken: `{ idle }`.
    Idle,
}

impl AuthCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let desk = session.state::<Desk>();
        match self {
            Self::Next => {
                let prompt = desk
                    .arrivals
                    .recv()
                    .await
                    .ok_or_else(|| CommandError::new("the authentication policy closed"))?;
                Ok(desk.take(prompt))
            }
            Self::Allow { prompt, account } => {
                let answer = desk.prompt(prompt)?.answer;
                answer
                    .send(AuthenticationDecision::Authenticate { account })
                    .map_err(|_| CommandError::new(format!("prompt {prompt} is no longer awaited")))?;
                Ok(Output::record([
                    ("prompt", prompt.into()),
                    ("decision", "authenticate".into()),
                ]))
            }
            Self::Decline { prompt } => {
                let answer = desk.prompt(prompt)?.answer;
                answer
                    .send(AuthenticationDecision::Decline)
                    .map_err(|_| CommandError::new(format!("prompt {prompt} is no longer awaited")))?;
                Ok(Output::record([
                    ("prompt", prompt.into()),
                    ("decision", "decline".into()),
                ]))
            }
            Self::Cancelled { prompt } => {
                let mut answer = desk.prompt(prompt)?.answer;
                answer.closed().await;
                let rejected = answer.send(AuthenticationDecision::Decline).is_err();
                Ok(Output::record([
                    ("prompt", prompt.into()),
                    ("late_answer_rejected", rejected.into()),
                ]))
            }
            Self::Idle => match desk.arrivals.try_recv() {
                Err(mpsc::error::TryRecvError::Empty) => {
                    Ok(Output::record([("idle", true.into())]))
                }
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    Err(CommandError::new("the authentication policy closed"))
                }
                Ok(prompt) => {
                    let Output::Record(mut fields) = desk.take(prompt) else {
                        unreachable!("a taken prompt is a record")
                    };
                    fields.insert(0, ("idle".to_owned(), false.into()));
                    Ok(Output::Record(fields))
                }
            },
        }
    }
}

/// The events signed outside Accounts, by id.
#[derive(Default)]
struct Signed(BTreeMap<EventId, Event>);

#[derive(Subcommand)]
enum SignedCommand {
    /// Signs an event with this secret key, which is not added to Accounts, and keeps it:
    /// `{ event_id, author }`. Whether Accounts holds the author is the script's setup.
    Create {
        /// The secret key, as nsec or hex.
        secret_key: String,
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
    },
}

impl SignedCommand {
    fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        let Self::Create {
            secret_key,
            content,
            kind,
        } = self;
        let keys = Keys::parse(&secret_key).map_err(|error| CommandError::from_error(&error))?;
        let event = EventBuilder::new(Kind::from(kind), content)
            .finalize(&keys)
            .map_err(|error| CommandError::from_error(&error))?;
        let output = Output::record([
            ("event_id", event.id.into()),
            ("author", event.pubkey.into()),
        ]);
        session.state::<Signed>().0.insert(event.id, event);
        Ok(output)
    }
}

fn signed(session: &mut Session, id: EventId) -> Result<Event, CommandError> {
    session
        .state::<Signed>()
        .0
        .get(&id)
        .cloned()
        .ok_or_else(|| CommandError::new(format!("no signed event {id}")))
}

fn only(relay: RelayUrl) -> Scope {
    Scope {
        sources: Sources {
            on_relays: Some(BTreeSet::from([relay])),
            ..Sources::default()
        },
        ..Scope::default()
    }
}

/// The publications kept, by number.
#[derive(Default)]
struct Kept {
    by_number: BTreeMap<u64, Publication>,
    last: u64,
}

#[derive(Subcommand)]
enum PublicationCommand {
    /// Publishes an event to one relay as the current account (or `--as`) without waiting
    /// and keeps the publication: `{ publication, event_id }`.
    Publish {
        /// The event content.
        content: String,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// The only relay to send to.
        #[arg(long)]
        relay: RelayUrl,
        /// Publish as this account instead of the current one.
        #[arg(long = "as")]
        account: Option<PublicKey>,
    },
    /// Publishes an already signed event (`/signed create`) to one relay without waiting
    /// and keeps the publication: `{ publication, event_id }`.
    #[command(name = "publish-signed")]
    PublishSigned {
        /// The event `/signed create` returned.
        event_id: EventId,
        /// The only relay to send to.
        #[arg(long)]
        relay: RelayUrl,
    },
    /// Waits until the event is signed, and, if asked, until a relay answered it:
    /// `{ publication, event_id, signed, answer, message }`, the answer being Accepted,
    /// Refused or Unanswered.
    Wait {
        /// The number `/publication publish` returned.
        publication: u64,
        /// Wait until some relay answered.
        #[arg(long)]
        answered: bool,
    },
}

impl PublicationCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Publish {
                content,
                kind,
                relay,
                account,
            } => {
                let scope = Scope {
                    account: account.map_or(Update::Inherit, |account| Update::set(Some(account))),
                    ..only(relay)
                };
                keep(
                    session,
                    scope,
                    EventBuilder::new(Kind::from(kind), content),
                )
            }
            Self::PublishSigned { event_id, relay } => {
                let event = signed(session, event_id)?;
                keep(session, only(relay), event)
            }
            Self::Wait {
                publication,
                answered,
            } => {
                let kept = session
                    .state::<Kept>()
                    .by_number
                    .get(&publication)
                    .ok_or_else(|| CommandError::new(format!("no publication {publication}")))?;
                let state = loop {
                    let state = kept
                        .current()
                        .ok_or_else(|| CommandError::new("the publication disappeared"))?;
                    if let Some(error) = state.error() {
                        return Err(CommandError::from_error(error));
                    }
                    if state.event().verify_signature()
                        && (!answered || state.answers().next().is_some())
                    {
                        break state;
                    }
                    if !kept.changed().await {
                        return Err(CommandError::new("the publication observation closed"));
                    }
                };
                let answer = state.answers().next().map(|(_, sent)| sent);
                Ok(Output::record([
                    ("publication", publication.into()),
                    ("event_id", state.event().id.into()),
                    ("signed", state.event().verify_signature().into()),
                    ("answer", answer_name(answer).into()),
                    ("message", answer.map(message).into()),
                ]))
            }
        }
    }
}

fn keep(
    session: &mut Session,
    scope: Scope,
    event: impl Into<EventInput>,
) -> Result<Output, CommandError> {
    let publication = session
        .fava()
        .scoped(scope)
        .map_err(|error| CommandError::from_error(&error))?
        .publish(event)
        .map_err(|error| CommandError::from_error(&error))?;
    let event_id = publication
        .current()
        .ok_or_else(|| CommandError::new("the publication disappeared"))?
        .event()
        .id;
    let kept = session.state::<Kept>();
    kept.last += 1;
    kept.by_number.insert(kept.last, publication);
    Ok(Output::record([
        ("publication", kept.last.into()),
        ("event_id", event_id.into()),
    ]))
}

fn answer_name(answer: Option<&Sent>) -> &'static str {
    match answer {
        None => "Unanswered",
        Some(Sent::Accepted { .. }) => "Accepted",
        Some(Sent::Refused { .. }) => "Refused",
    }
}

fn message(sent: &Sent) -> &str {
    match sent {
        Sent::Accepted { message } | Sent::Refused { message } => message,
    }
}

/// A send in flight; its task ends with the session.
struct Flight(JoinHandle<Option<Sent>>);

impl Drop for Flight {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// The sends started, by number.
#[derive(Default)]
struct Flights {
    by_number: BTreeMap<u64, Flight>,
    last: u64,
}

#[derive(Subcommand)]
enum SendCommand {
    /// Hands a signed event (`/signed create`) to a relay with `Relay::send` and returns at
    /// once: `{ send }`.
    Start {
        /// The relay.
        relay: RelayUrl,
        /// The event `/signed create` returned.
        event_id: EventId,
    },
    /// Waits for the relay's answer to a send: `{ send, accepted, message }`.
    Settled {
        /// The number `/send start` returned.
        send: u64,
    },
    /// Fails if the send settles within the time, else shows it still waiting. A deadline of
    /// this command, not the send's.
    Unsettled {
        /// The number `/send start` returned.
        send: u64,
        /// How long it must stay unsettled, in milliseconds.
        #[arg(long)]
        ms: u64,
    },
}

impl SendCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Start { relay, event_id } => {
                let event = signed(session, event_id)?;
                let send = session.fava().relays().relay(relay, None).send(event);
                let flights = session.state::<Flights>();
                flights.last += 1;
                flights
                    .by_number
                    .insert(flights.last, Flight(tokio::spawn(send)));
                Ok(Output::record([("send", flights.last.into())]))
            }
            Self::Settled { send } => {
                let flight = flight(session, send)?;
                let sent = (&mut flight.0)
                    .await
                    .map_err(|error| CommandError::from_error(&error))?
                    .ok_or_else(|| CommandError::new("fava shut down before the relay answered"))?;
                Ok(Output::record([
                    ("send", send.into()),
                    ("accepted", matches!(sent, Sent::Accepted { .. }).into()),
                    ("message", message(&sent).into()),
                ]))
            }
            Self::Unsettled { send, ms } => {
                let flight = flight(session, send)?;
                match tokio::time::timeout(Duration::from_millis(ms), &mut flight.0).await {
                    Err(_) => Ok(Output::record([
                        ("send", send.into()),
                        ("settled", false.into()),
                    ])),
                    Ok(_) => Err(CommandError::new(format!(
                        "send {send} settled within {ms} ms"
                    ))),
                }
            }
        }
    }
}

fn flight(session: &mut Session, send: u64) -> Result<&mut Flight, CommandError> {
    session
        .state::<Flights>()
        .by_number
        .get_mut(&send)
        .ok_or_else(|| CommandError::new(format!("no send {send}")))
}

/// A read kept across lines, and the one relay it asks.
struct Reading {
    _subscription: Subscription,
    live: Live<Results>,
    relay: RelayUrl,
}

/// The reads kept, by number.
#[derive(Default)]
struct Reads {
    by_number: BTreeMap<u64, Reading>,
    last: u64,
}

#[derive(Subcommand)]
enum ReadCommand {
    /// Subscribes to events of a kind, asking only this relay, and keeps the read:
    /// `{ read }`.
    Open {
        /// The only relay to ask.
        relay: RelayUrl,
        /// The event kind.
        #[arg(long)]
        kind: u16,
        /// Only this author's events.
        #[arg(long)]
        author: Option<PublicKey>,
        /// At most this many events.
        #[arg(long)]
        limit: Option<usize>,
    },
    /// Waits until the relay sent EOSE to the read, and shows the events that relay sent it:
    /// `{ read, events }`. Fails if the relay closed the REQ.
    Wait {
        /// The number `/read open` returned.
        read: u64,
    },
    /// Drops the read and waits until its relay is no longer connected.
    Release {
        /// The number `/read open` returned.
        read: u64,
    },
}

impl ReadCommand {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Open {
                relay,
                kind,
                author,
                limit,
            } => {
                let mut filter = Filter::new().kind(Kind::from(kind));
                if let Some(author) = author {
                    filter = filter.author(author);
                }
                if let Some(limit) = limit {
                    filter = filter.limit(limit);
                }
                let subscription = session
                    .fava()
                    .scoped(only(relay.clone()))
                    .map_err(|error| CommandError::from_error(&error))?
                    .subscribe(Request::new([filter]))
                    .map_err(|error| CommandError::from_error(&error))?;
                let live = subscription.live();
                let reads = session.state::<Reads>();
                reads.last += 1;
                reads.by_number.insert(
                    reads.last,
                    Reading {
                        _subscription: subscription,
                        live,
                        relay,
                    },
                );
                Ok(Output::record([("read", reads.last.into())]))
            }
            Self::Wait { read } => {
                let reading = session
                    .state::<Reads>()
                    .by_number
                    .get_mut(&read)
                    .ok_or_else(|| CommandError::new(format!("no read {read}")))?;
                let relay = reading.relay.clone();
                let level = wait_until(&mut reading.live, |results| {
                    match results.relays.get(&relay) {
                        Some(reply) => match &reply.closed {
                            Some(message) => Err(CommandError::new(format!(
                                "{relay} closed the REQ: {message:?}"
                            ))),
                            None => Ok(reply.eosed),
                        },
                        None => Ok(false),
                    }
                })
                .await?;
                let source = Source::Relay(relay);
                let mut events: Vec<_> = level
                    .value()
                    .events
                    .values()
                    .filter(|record| record.sources().contains(&source))
                    .map(|record| record.event())
                    .collect();
                events.sort_by_key(|event| (event.created_at, event.id));
                Ok(Output::record([
                    ("read", read.into()),
                    (
                        "events",
                        Output::List(events.into_iter().map(event_output).collect()),
                    ),
                ]))
            }
            Self::Release { read } => {
                let reading = session
                    .state::<Reads>()
                    .by_number
                    .remove(&read)
                    .ok_or_else(|| CommandError::new(format!("no read {read}")))?;
                let relay = reading.relay.clone();
                drop(reading);
                let mut connected = session.fava().relays().relay(relay, None).connected();
                wait_until(&mut connected, |connected| Ok(!*connected)).await?;
                Ok(Output::record([("released", read.into())]))
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<AuthApp>()
}
