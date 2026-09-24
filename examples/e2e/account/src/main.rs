//! The account vertical's REPL: the shared `/key` and `/account`, plus `/profile`.

use std::process::ExitCode;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, CommandError, Commands, KeyCommand, Output, PublishArgs, ReadArgs, Session,
};
use nostr::prelude::{Filter, IntoEventBuilder, Kind, Metadata, PublicKey};

#[derive(Subcommand)]
enum AccountApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// An account's profile (kind 0).
    #[command(subcommand)]
    Profile(Profile),
}

#[derive(Subcommand)]
enum Profile {
    /// Publishes exactly the fields given, replacing the account's whole profile.
    Set {
        /// The profile name.
        #[arg(long)]
        name: Option<String>,
        /// The profile description.
        #[arg(long)]
        about: Option<String>,
        /// The picture URL.
        #[arg(long)]
        picture: Option<String>,
        #[command(flatten)]
        publish: PublishArgs,
    },
    /// Reads the newest profile: `{ public_key, name, about, picture, created_at }` or null.
    Show {
        /// The account; the current account when absent.
        public_key: Option<PublicKey>,
        #[command(flatten)]
        read: ReadArgs,
    },
}

impl Commands for AccountApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Profile(command) => command.run(session).await,
        }
    }
}

impl Profile {
    async fn run(self, session: &Session) -> Result<Output, CommandError> {
        match self {
            Self::Set {
                name,
                about,
                picture,
                publish,
            } => {
                let metadata = Metadata {
                    name,
                    about,
                    picture,
                    ..Metadata::default()
                };
                publish
                    .publish(session, metadata.into_event_builder())
                    .await
            }
            Self::Show { public_key, read } => {
                let author = subject(session, public_key)?;
                let filter = Filter::new().kind(Kind::Metadata).author(author);
                let Some(event) = read.newest(session, filter).await? else {
                    return Ok(Output::Null);
                };
                let metadata = Metadata::from_json(&event.content)
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([
                    ("public_key", author.into()),
                    ("name", metadata.name.into()),
                    ("about", metadata.about.into()),
                    ("picture", metadata.picture.into()),
                    ("created_at", event.created_at.as_secs().into()),
                ]))
            }
        }
    }
}

/// The named account, or the current one.
fn subject(session: &Session, public_key: Option<PublicKey>) -> Result<PublicKey, CommandError> {
    public_key
        .or_else(|| session.fava().accounts().snapshot().current())
        .ok_or_else(|| CommandError::new("NoCurrentAccount"))
}

fn main() -> ExitCode {
    e2e_repl::run::<AccountApp>()
}
