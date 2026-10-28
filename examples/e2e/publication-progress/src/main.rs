//! The publication-progress REPL: publish an unsigned event, then follow its signature, routing
//! and exact relay answers through fava's own API. At a terminal a live publication is drawn as
//! a card that follows it.
//!
//! The session is fava's API, evaluated at a prompt or from a script. The app installs a
//! fallback router with no relay, so a publication with no exclusive relays targets what
//! `fallback().add(..)` gave it; its one module, `publication_progress`, hands that router out.
use std::error::Error;
use std::process::ExitCode;

use e2e_repl::{App, Function, Module, Native, State, Value, params};
use fava::Fava;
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
            e2e_repl::fava_router_fallback(),
            progress(),
        ]
    }

    fn configure(fava: Fava, state: &mut State) -> Result<Fava, Box<dyn Error>> {
        let fallback = Fallback::new();
        fava.routing()
            .install(Routers::new().with(fallback.clone()));
        state.set(fallback);
        Ok(fava)
    }
}

/// The app's module: the router `configure` installed.
fn progress() -> Module {
    Module::new("publication_progress").function(Function::sync(
        "fallback",
        None,
        params![],
        "pub fn fallback() -> Fallback",
        "The fallback router installed in this session, which starts with no relay.",
        |call| {
            Ok(Value::Native(Native::Fallback(
                call.state::<Fallback>()?.clone(),
            )))
        },
    ))
}

fn main() -> ExitCode {
    e2e_repl::run::<ProgressApp>()
}
