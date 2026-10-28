//! The publication-progress REPL: publish an unsigned event, then follow its signature, routing
//! and exact relay answers through fava's own API.
//!
//! The session is fava's API, evaluated at a prompt or from a script; the app mounts the modules
//! it needs and installs the fixture's two relays as the fallback router, so a publication with
//! no exclusive relays targets both.
use std::error::Error;
use std::process::ExitCode;

use e2e_repl::{App, Module, State};
use fava::Fava;
use fava_primitives::RelayUrl;
use fava_router_fallback::Fallback;
use fava_routing::Routers;

struct ProgressApp;

impl App for ProgressApp {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_live(),
            e2e_repl::fava_publications(),
            e2e_repl::fava_primitives(),
        ]
    }

    fn configure(fava: Fava, _: &mut State) -> Result<Fava, Box<dyn Error>> {
        let fallback = Fallback::new();
        for name in ["FAVA_E2E_ACCEPT_URL", "FAVA_E2E_REFUSE_URL"] {
            fallback.add(std::env::var(name)?.parse::<RelayUrl>()?);
        }
        fava.routing().install(Routers::new().with(fallback));
        Ok(fava)
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<ProgressApp>()
}
