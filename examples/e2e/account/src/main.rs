//! Account selection, signing, publication and reactive account-scoped reads.
use std::collections::{BTreeMap, BTreeSet};
use std::process::ExitCode;
use std::sync::Arc;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, Session, event_output,
    live_author_filters, subscribe_on, wait_for_records,
};
use fava::{FilterInput, Scope, Sources, Subscription, Update};
use fava_event_model::EventRecord;
use nostr::prelude::{Event, EventBuilder, EventId, Filter, Kind, PublicKey, RelayUrl};

#[derive(Subcommand)]
enum AccountApp {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    /// Current account and known signer availability.
    Status,
    /// Signs without publishing, retaining the signed event for /publish.
    Sign {
        content: String,
        #[arg(long)]
        kind: u16,
        #[arg(long = "as")]
        account: Option<PublicKey>,
    },
    /// Publishes a previously signed event to these relays.
    Publish {
        event: EventId,
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
    /// Counts local events of this kind.
    Count {
        #[arg(long)]
        kind: u16,
    },
    /// Reads this exact event on a relay and reports its body.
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

#[derive(Default)]
struct State {
    signed: BTreeMap<EventId, Event>,
    watches: BTreeMap<u64, Subscription>,
    next: u64,
}

impl Commands for AccountApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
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
                ]))
            }
            Self::Sign {
                content,
                kind,
                account,
            } => {
                let signed = session
                    .fava()
                    .scoped(Scope {
                        account: account.map_or(Update::Inherit, |key| Update::set(Some(key))),
                        ..Default::default()
                    })
                    .sign(EventBuilder::new(Kind::from(kind), content))
                    .map_err(|e| CommandError::from_error(&e))?;
                let output = event_output(&signed);
                session.state::<State>().signed.insert(signed.id, signed);
                Ok(output)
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
                    .publish(EventRecord::new(Arc::new(signed.into()), BTreeMap::new()))
                    .map_err(|e| CommandError::from_error(&e))?;
                Ok(Output::record([
                    ("event_id", event.into()),
                    ("publication", id.to_string().into()),
                ]))
            }
            Self::Count { kind } => Ok(Output::Number(
                session
                    .fava()
                    .default()
                    .count(&[Filter::new().kind(Kind::from(kind))]),
            )),
            Self::Read { event, relay } => {
                let subscription =
                    subscribe_on(session.fava(), relay.clone(), Filter::new().id(event));
                let mut records = subscription.records();
                let found = wait_for_records(&subscription, &mut records, |records, _| {
                    records
                        .iter()
                        .any(|r| r.id() == event && matches!(r.relays().get(&relay), Some(Some(_))))
                })
                .await?;
                let record = found
                    .value()
                    .iter()
                    .find(|record| record.id() == event)
                    .unwrap();
                Ok(event_output(
                    &record
                        .event()
                        .to_signed_event()
                        .expect("relay read is signed"),
                ))
            }
            Self::Follow { kind, relay } => {
                let authors = session
                    .fava()
                    .accounts()
                    .live()
                    .map(|accounts| accounts.current().into_iter().collect::<BTreeSet<_>>());
                let request: FilterInput = live_author_filters(Kind::from(kind), authors);
                let subscription = subscribe_on(session.fava(), relay, request);
                let state = session.state::<State>();
                state.next += 1;
                state.watches.insert(state.next, subscription);
                Ok(Output::record([("watch", state.next.into())]))
            }
            Self::Changed { watch, event } => {
                let subscription = session
                    .state::<State>()
                    .watches
                    .get(&watch)
                    .ok_or_else(|| CommandError::new(format!("no watch {watch}")))?;
                let mut records = subscription.records();
                let level = wait_for_records(subscription, &mut records, |records, _| {
                    records.len() == 1 && records[0].id() == event
                })
                .await?;
                Ok(event_output(
                    &level.value()[0]
                        .event()
                        .to_signed_event()
                        .expect("published event is signed"),
                ))
            }
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<AccountApp>()
}
