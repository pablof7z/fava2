//! Account selection, signing, publication and reactive account-scoped reads.
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, Binding, CommandError, Commands, KeyCommand, Output, Session, event_output,
    live_author_filters, parse_public_key, subscribe_on, wait_for_events,
};
use fava::{FilterInput, Scope, Sources, Subscription, Update};
use fava_event_builder::EventBuilder;
use fava_primitives::{Event, EventId, Filter, Kind, PublicKey, RelayUrl};

#[derive(Subcommand)]
enum AccountApp {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    /// Current account and known signer availability.
    Status,
    /// Signs an event and retains it for /publish.
    Sign {
        content: String,
        #[arg(long)]
        kind: u16,
        #[arg(long = "as", value_parser = parse_public_key)]
        account: Option<PublicKey>,
    },
    /// Publishes a previously signed event to these relays.
    Publish {
        event: EventId,
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
    /// Reads this exact event from a relay.
    Read {
        event: EventId,
        #[arg(long)]
        relay: RelayUrl,
    },
    /// Opens a live read whose author follows current account selection.
    Follow {
        #[arg(long)]
        kind: u16,
        #[arg(long)]
        relay: RelayUrl,
    },
    /// Waits until this retained read shows the named event.
    Changed { watch: u64, event: EventId },
}

type CollectedRead = (
    Subscription,
    fava_live::Live<Arc<[Arc<fava_primitives::Event>]>>,
);

#[derive(Default)]
struct State {
    signed: BTreeMap<EventId, Event>,
    watches: BTreeMap<u64, CollectedRead>,
    next: u64,
}

impl Commands for AccountApp {
    async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await.map(Binding::from),
            Self::Account(command) => command.run(session).await,
            Self::Status => {
                let accounts = session.fava().accounts().snapshot();
                Ok(Output::record([
                    ("current", accounts.current().into()),
                    (
                        "accounts",
                        Output::List(
                            accounts
                                .accounts()
                                .iter()
                                .map(|account| {
                                    Output::record([
                                        ("public_key", account.public_key().into()),
                                        ("can_sign", account.can_sign().into()),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
                .into())
            }
            Self::Sign {
                content,
                kind,
                account,
            } => {
                let author = account
                    .or_else(|| session.fava().accounts().current_account())
                    .ok_or_else(|| CommandError::new("no account selected"))?;
                let signed = session
                    .fava()
                    .scoped(Scope {
                        account: Update::set(Some(author)),
                        ..Default::default()
                    })
                    .sign(
                        EventBuilder::new()
                            .kind(kind)
                            .content(content)
                            .finalize(author)
                            .map_err(|e| CommandError::from_error(&e))?,
                    )
                    .await
                    .map_err(|e| CommandError::from_error(&e))?;
                let output = event_output(&signed);
                session.state::<State>().signed.insert(signed.id, signed);
                Ok(output.into())
            }
            Self::Publish { event, relays } => {
                let signed = session
                    .state::<State>()
                    .signed
                    .get(&event)
                    .cloned()
                    .ok_or_else(|| CommandError::new(format!("no signed event {event}")))?;
                let id = session
                    .fava()
                    .scoped(Scope {
                        sources: Sources {
                            exclusive_relays: Update::set(Some(relays.into_iter().collect())),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .publish(Arc::new(signed))
                    .map_err(|e| CommandError::from_error(&e))?;
                Ok(Output::record([
                    ("event_id", event.into()),
                    ("publication", id.to_string().into()),
                ])
                .into())
            }
            Self::Read { event, relay } => {
                let (subscription, mut records) =
                    subscribe_on(session.fava(), relay.clone(), Filter::new().id(event));
                let found = wait_for_events(&subscription, &mut records, |records, _| {
                    records.iter().any(|record| record.id == event)
                })
                .await?;
                let record = found
                    .value()
                    .iter()
                    .find(|record| record.id == event)
                    .unwrap();
                Ok(event_output(record).into())
            }
            Self::Follow { kind, relay } => {
                let authors = session
                    .fava()
                    .accounts()
                    .live()
                    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
                let request: FilterInput = live_author_filters(Kind::from(kind), authors);
                let collection = subscribe_on(session.fava(), relay, request);
                let state = session.state::<State>();
                state.next += 1;
                state.watches.insert(state.next, collection);
                Ok(Output::record([("watch", state.next.into())]).into())
            }
            Self::Changed { watch, event } => {
                let (subscription, records) = session
                    .state::<State>()
                    .watches
                    .get_mut(&watch)
                    .ok_or_else(|| CommandError::new(format!("no watch {watch}")))?;
                let level = wait_for_events(subscription, records, |records, _| {
                    records.len() == 1 && records[0].id == event
                })
                .await?;
                Ok(event_output(&level.value()[0]).into())
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<AccountApp>()
}
