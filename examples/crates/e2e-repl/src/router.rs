//! `/router`: the routers an app installed, and the relays each one uses.
//!
//! An app calls [`install_routers`] in `Commands::configure`. That installs `Outbox` then
//! `Fallback`, both empty, and keeps their handles in the session's state. The person (or a
//! script) gives them relays with `/router outbox add` and `/router fallback add`.

use clap::Subcommand;
use fava::Fava;
use fava_primitives::RelayUrl;
use fava_router_fallback::Fallback;
use fava_router_outbox::{Outbox, OutboxConfig};
use fava_routing::Routers;

use crate::{Binding, CommandError, Output, Session, States};

/// The handles of the installed routers, kept in the session's state.
#[derive(Default)]
struct Installed {
    outbox: Option<Outbox>,
    fallback: Option<Fallback>,
}

/// Installs `Outbox` then `Fallback`, both without relays, and keeps their handles for
/// [`RouterCommand`]. Call it from `Commands::configure`.
pub fn install_routers(fava: &Fava, state: &mut States) {
    let outbox = Outbox::new(fava, OutboxConfig::default());
    let fallback = Fallback::new();
    fava.routing()
        .install(Routers::new().with(outbox.clone()).with(fallback.clone()));
    let installed = state.get::<Installed>();
    installed.outbox = Some(outbox);
    installed.fallback = Some(fallback);
}

/// `/router`, shared by each REPL that routes.
#[derive(Subcommand)]
pub enum RouterCommand {
    /// Every router and its relays, in the order they run:
    /// `[{ router, relays }]`.
    List,
    /// The outbox router. Its relays are the indexers asked for authors' relay lists.
    #[command(subcommand)]
    Outbox(OutboxCommand),
    /// The fallback router, which covers what the routers before it left uncovered.
    #[command(subcommand)]
    Fallback(FallbackCommand),
}

#[derive(Subcommand)]
pub enum OutboxCommand {
    /// Adds an indexer; open routes gain what it finds: `{ router, relays }`.
    Add {
        /// The indexer.
        relay: RelayUrl,
    },
}

#[derive(Subcommand)]
pub enum FallbackCommand {
    /// Adds a fallback relay; open routes gain it: `{ router, relays }`.
    Add {
        /// The relay.
        relay: RelayUrl,
    },
}

impl RouterCommand {
    pub async fn run(self, session: &mut Session) -> Result<Binding, CommandError> {
        let installed = session.state::<Installed>();
        let (Some(outbox), Some(fallback)) = (&installed.outbox, &installed.fallback) else {
            return Err(CommandError::new(
                "this app installed no routers with install_routers",
            ));
        };
        match self {
            Self::List => Ok(Output::List(vec![
                router_output("outbox", relays(outbox.relays().snapshot().iter())),
                router_output("fallback", relays(fallback.relays().snapshot().iter())),
            ])
            .into()),
            Self::Outbox(OutboxCommand::Add { relay }) => {
                outbox.add(relay);
                Ok(router_output("outbox", relays(outbox.relays().snapshot().iter())).into())
            }
            Self::Fallback(FallbackCommand::Add { relay }) => {
                fallback.add(relay);
                Ok(router_output("fallback", relays(fallback.relays().snapshot().iter())).into())
            }
        }
    }
}

fn relays<'a>(relays: impl Iterator<Item = &'a RelayUrl>) -> Output {
    Output::List(relays.map(Into::into).collect())
}

fn router_output(router: &str, relays: Output) -> Output {
    Output::record([
        ("router", Output::Text(router.to_owned())),
        ("relays", relays),
    ])
}
