//! Live publication signing, routing and exact relay answers.
use clap::Subcommand;
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, Session, parse_public_key,
};
use fava::{Fava, Scope, Sources, Update};
use fava_event_builder::EventBuilder;
use fava_live::Live;
use fava_primitives::{PublicKey, RelayUrl};
use fava_publications::{PublicationId, PublicationState, RelayAnswer};
use fava_router_fallback::Fallback;
use fava_routing::Routers;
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
    /// Submits an unsigned event and returns its initial progress; signing continues afterward.
    Publish {
        content: String,
        #[arg(long)]
        kind: u16,
        #[arg(long = "as", value_parser = parse_public_key)]
        account: Option<PublicKey>,
        #[arg(long = "relay")]
        relays: Vec<RelayUrl>,
    },
    /// Reads this publication's current progress.
    Show { publication: u64 },
    /// Awaits the next change, returning immediately for terminal records or signing errors.
    Wait { publication: u64 },
    /// Stops remaining delivery and returns the retained progress.
    Stop { publication: u64 },
}

#[derive(Default)]
struct Kept {
    publications: BTreeMap<u64, (PublicationId, Live<PublicationState>)>,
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
                let author = account
                    .or_else(|| session.fava().accounts().current_account())
                    .ok_or_else(|| {
                        CommandError::new("no current account; supply --as or select an account")
                    })?;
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
                let event = EventBuilder::new()
                    .kind(kind)
                    .content(content)
                    .finalize(author)
                    .map_err(|e| CommandError::from_error(&e))?;
                let id = scoped
                    .publish(Arc::new(event))
                    .map_err(|e| CommandError::from_error(&e))?;
                let kept = session.state::<Kept>();
                kept.next += 1;
                let number = kept.next;
                let progress = scoped.publication(id).expect("admitted publication exists");
                let output = snapshot(number, &progress.snapshot());
                kept.publications.insert(number, (id, progress));
                Ok(output)
            }
            Self::Publication(PublicationCommand::Show { publication }) => {
                let (_, progress) = session
                    .state::<Kept>()
                    .publications
                    .get(&publication)
                    .ok_or_else(|| CommandError::new(format!("no publication {publication}")))?;
                Ok(snapshot(publication, &progress.snapshot()))
            }
            Self::Publication(PublicationCommand::Wait { publication }) => {
                let (_, progress) = session
                    .state::<Kept>()
                    .publications
                    .get_mut(&publication)
                    .ok_or_else(|| CommandError::new(format!("no publication {publication}")))?;
                wait_for_change(progress).await?;
                Ok(snapshot(publication, &progress.snapshot()))
            }
            Self::Publication(PublicationCommand::Stop { publication }) => {
                let id = session
                    .state::<Kept>()
                    .publications
                    .get(&publication)
                    .ok_or_else(|| CommandError::new(format!("no publication {publication}")))?
                    .0;
                let scoped = session.fava().default();
                scoped
                    .stop_publication(id)
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(snapshot(
                    publication,
                    &scoped.publication(id).unwrap().snapshot(),
                ))
            }
        }
    }
}

async fn wait_for_change(progress: &mut Live<PublicationState>) -> Result<(), CommandError> {
    let state = progress.snapshot();
    if !state.record.is_terminal() && state.signing_error.is_none() {
        progress
            .changed()
            .await
            .map_err(|error| CommandError::from_error(&error))?;
    }
    Ok(())
}

fn snapshot(number: u64, state: &PublicationState) -> Output {
    let publication = &state.record;
    Output::record([
        ("publication", number.into()),
        ("event_id", publication.event.id.into()),
        ("signed", publication.event.sig.is_some().into()),
        ("routing_finished", publication.routing_finished.into()),
        ("stopped", publication.stopped.into()),
        (
            "awaiting_signature",
            (!publication.stopped
                && publication.event.sig.is_none()
                && state.signing_error.is_none())
            .into(),
        ),
        (
            "signing_error",
            state
                .signing_error
                .as_ref()
                .map_or(Output::Null, |error| error.to_string().into()),
        ),
        (
            "pending",
            Output::List(publication.unanswered_relays().map(Into::into).collect()),
        ),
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
                        let (name, message) = match answer {
                            RelayAnswer::Accepted { message } => ("Accepted", message),
                            RelayAnswer::Refused { message } => ("Refused", message),
                        };
                        Output::record([
                            ("relay", relay.into()),
                            ("answer", name.into()),
                            ("message", message.as_str().into()),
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

#[cfg(test)]
mod tests {
    use super::*;
    use fava_accounts::{FavaAccounts, Signer, SignerAvailability, SignerError};
    use fava_primitives::{Event, Signature};
    use fava_publications::{FavaPublications, PublicationRecord, PublicationStore, StoreFailure};
    use fava_routing::FavaRouting;
    use fava_test_support::TestAccount;
    use std::sync::Mutex;
    use std::time::Duration;

    #[derive(Default)]
    struct Store(Mutex<Vec<PublicationRecord>>);
    impl PublicationStore for Store {
        fn load(&self) -> Result<Vec<PublicationRecord>, StoreFailure> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, record: &PublicationRecord) -> Result<(), StoreFailure> {
            let mut records = self.0.lock().unwrap();
            records.retain(|current| current.id != record.id);
            records.push(record.clone());
            Ok(())
        }
    }
    struct DecliningSigner(PublicKey);
    impl Signer for DecliningSigner {
        fn public_key(&self) -> PublicKey {
            self.0
        }
        fn availability(&self) -> SignerAvailability {
            SignerAvailability::Available
        }
        fn sign(&self, _: &Event) -> Result<Signature, SignerError> {
            Err(SignerError::new("Alice declined signing"))
        }
    }

    #[tokio::test]
    async fn wait_and_output_report_an_actual_signing_failure_then_cancellation() {
        let author = TestAccount::new("alice").public_key();
        let event = Arc::new(
            EventBuilder::new()
                .kind(1)
                .content("declined")
                .finalize(author)
                .unwrap(),
        );
        let owner = FavaPublications::open(Store::default()).unwrap();
        let accounts = FavaAccounts::new();
        owner.start_delivery(accounts.clone(), FavaRouting::new(), |_, _| {
            panic!("an unsigned event must not send")
        });
        let id = owner
            .publish(
                event,
                fava::ResolvedScope::from(Scope {
                    sources: Sources {
                        exclusive_relays: Update::set(Some(
                            [RelayUrl::parse("wss://failure.example").unwrap()].into(),
                        )),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            )
            .unwrap();
        let mut progress = owner.publication(id).unwrap();
        assert!(
            snapshot(1, &progress.snapshot())
                .render()
                .contains("\"awaiting_signature\":true")
        );
        accounts.add_signer(Arc::new(DecliningSigner(author)));
        tokio::time::timeout(Duration::from_secs(1), wait_for_change(&mut progress))
            .await
            .unwrap()
            .unwrap();
        let output = snapshot(1, &progress.snapshot()).render();
        assert!(output.contains("\"awaiting_signature\":false"), "{output}");
        assert!(
            output.contains("\"signing_error\":\"Alice declined signing\""),
            "{output}"
        );
        assert!(output.contains("\"signed\":false"), "{output}");
        // A known failure returns immediately rather than waiting for an invented retry.
        tokio::time::timeout(Duration::from_secs(1), wait_for_change(&mut progress))
            .await
            .unwrap()
            .unwrap();
        owner.stop(id).unwrap();
        tokio::time::timeout(Duration::from_secs(1), wait_for_change(&mut progress))
            .await
            .unwrap()
            .unwrap();
        let output = snapshot(1, &progress.snapshot()).render();
        assert!(output.contains("\"stopped\":true"), "{output}");
        assert!(output.contains("\"awaiting_signature\":false"), "{output}");
    }
}
