//! Explicit publication snapshots: intentions and exact relay answers, without completion policy.
use clap::Subcommand;
use e2e_repl::{AccountCommand, CommandError, Commands, KeyCommand, Output, Session};
use fava::{Fava, Scope, Sources, Update};
use fava_event_model::EventRecord;
use fava_publications::{PublicationId, PublicationRecord, RelayAnswer};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
use nostr::prelude::{EventBuilder, Kind, PublicKey, RelayUrl};
use std::collections::BTreeMap;
use std::error::Error;
use std::process::ExitCode;
use std::sync::Arc;

#[derive(Subcommand)]
enum App {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    #[command(subcommand)]
    Publication(PublicationCommand),
}

#[derive(Subcommand)]
enum PublicationCommand {
    /// Signs and submits an event, returning the current saved publication facts.
    Publish {
        content: String,
        #[arg(long)]
        kind: u16,
        #[arg(long = "as")]
        account: Option<PublicKey>,
        #[arg(long = "relay")]
        relays: Vec<RelayUrl>,
    },
    /// Reads the record now. Repeat explicitly to see later relay answers.
    Show { publication: u64 },
}

#[derive(Default)]
struct Kept {
    ids: BTreeMap<u64, PublicationId>,
    next: u64,
}

impl Commands for App {
    fn configure(fava: Fava) -> Result<Fava, Box<dyn Error>> {
        let relays = ["FAVA_E2E_ACCEPT_URL", "FAVA_E2E_REFUSE_URL"]
            .into_iter()
            .map(|name| Ok(std::env::var(name)?.parse::<RelayUrl>()?))
            .collect::<Result<Vec<_>, Box<dyn Error>>>()?;
        fava.routing()
            .install(Routers::new().with(Fallback::new(relays)));
        Ok(fava)
    }
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Publication(PublicationCommand::Publish {
                content,
                kind,
                account,
                relays,
            }) => {
                let scoped = session.fava().scoped(Scope {
                    account: account.map_or(Update::Inherit, |key| Update::set(Some(key))),
                    sources: Sources {
                        exclusive_relays: if relays.is_empty() {
                            Update::Inherit
                        } else {
                            Update::set(Some(relays.into_iter().collect()))
                        },
                        ..Default::default()
                    },
                });
                let signed = scoped
                    .sign(EventBuilder::new(Kind::from(kind), content))
                    .await
                    .map_err(|e| CommandError::from_error(&e))?;
                let id = scoped
                    .publish(EventRecord::new(Arc::new(signed.into()), BTreeMap::new()))
                    .map_err(|e| CommandError::from_error(&e))?;
                let kept = session.state::<Kept>();
                kept.next += 1;
                let number = kept.next;
                kept.ids.insert(number, id);
                Ok(snapshot(
                    number,
                    &scoped.publication(id).expect("admitted publication exists"),
                ))
            }
            Self::Publication(PublicationCommand::Show { publication }) => {
                let id = *session
                    .state::<Kept>()
                    .ids
                    .get(&publication)
                    .ok_or_else(|| CommandError::new(format!("no publication {publication}")))?;
                let record = session
                    .fava()
                    .default()
                    .publication(id)
                    .expect("retained publication exists");
                Ok(snapshot(publication, &record))
            }
        }
    }
}

fn snapshot(number: u64, publication: &PublicationRecord) -> Output {
    Output::record([
        ("publication", number.into()),
        ("event_id", publication.event_record.id().into()),
        (
            "signed",
            publication.event_record.event().sig.is_some().into(),
        ),
        ("routing_finished", publication.routing_finished.into()),
        ("stopped", publication.stopped.into()),
        (
            "targets",
            Output::List(publication.targets.iter().map(Into::into).collect()),
        ),
        (
            "answers",
            Output::List(
                publication
                    .answers
                    .iter()
                    .map(|(relay, answer)| {
                        let (name, message, observed_at) = match answer {
                            RelayAnswer::Accepted { message, at } => {
                                ("Accepted", message, Some(at.as_secs()))
                            }
                            RelayAnswer::Refused { message } => ("Refused", message, None),
                        };
                        Output::record([
                            ("relay", relay.into()),
                            ("answer", name.into()),
                            ("message", message.as_str().into()),
                            (
                                "observed_at",
                                observed_at.map(Output::Number).unwrap_or(Output::Null),
                            ),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn main() -> ExitCode {
    e2e_repl::run::<App>()
}
