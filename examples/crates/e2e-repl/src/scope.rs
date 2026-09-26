//! The command every vertical mounts to set what its operations ask by default: `/scope`.

use std::collections::BTreeSet;

use clap::Subcommand;
use fava::{Scope, Sources};
use nostr::prelude::RelayUrl;

use crate::output::{CommandError, Output};
use crate::run::Session;

/// `/scope`
#[derive(Subcommand)]
pub enum ScopeCommand {
    /// Makes every operation ask and publish to exactly these relays unless it
    /// names its own (`Fava::apply`): `{ relays }`.
    Apply {
        /// A relay. Give one or more.
        #[arg(long = "relay", required = true)]
        relays: Vec<RelayUrl>,
    },
}

impl ScopeCommand {
    /// Runs the command.
    pub async fn run(self, session: &mut Session) -> Result<Output, CommandError> {
        match self {
            Self::Apply { relays } => {
                let named: BTreeSet<RelayUrl> = relays.into_iter().collect();
                session
                    .fava()
                    .apply(Scope {
                        sources: Sources {
                            on_relays: Some(named.clone()),
                            ..Sources::default()
                        },
                        ..Scope::default()
                    })
                    .map_err(|error| CommandError::from_error(&error))?;
                Ok(Output::record([(
                    "relays",
                    Output::List(named.iter().map(Into::into).collect()),
                )]))
            }
        }
    }
}
