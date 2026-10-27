//! Builds, edits, signs, validates and inspects events by name. It defines no command of its own:
//! it mounts the shared `/key`, `/account`, `/event` and `/inspect`.
use std::process::ExitCode;

use clap::Subcommand;
use e2e_repl::{
    AccountCommand, Binding, CommandError, Commands, EventCommand, KeyCommand, Session,
};

#[derive(Subcommand)]
enum App {
    #[command(subcommand)]
    Key(KeyCommand),
    #[command(subcommand)]
    Account(AccountCommand),
    #[command(subcommand)]
    Event(EventCommand),
}

impl Commands for App {
    async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<App>()
}
