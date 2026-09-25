//! The account vertical's REPL: the shared `/key`, `/account` and `/event`.

use std::process::ExitCode;

use clap::Subcommand;
use e2e_repl::{AccountCommand, CommandError, Commands, EventCommand, KeyCommand, Output, Session};

#[derive(Subcommand)]
enum AccountApp {
    /// Keys.
    #[command(subcommand)]
    Key(KeyCommand),
    /// Accounts.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Events of any kind, published as and read for accounts.
    #[command(subcommand)]
    Event(EventCommand),
}

impl Commands for AccountApp {
    async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Key(command) => command.run(session).await,
            Self::Account(command) => command.run(session).await,
            Self::Event(command) => command.run(session).await,
        }
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<AccountApp>()
}
