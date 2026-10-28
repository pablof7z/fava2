//! The replaceable-update REPL: edit a follow list from the record the app selected, and
//! publish the complete edit later, whatever replaced the list in between.
//!
//! The session is fava's own API, evaluated at a prompt or from a script; the app mounts the
//! modules it needs and has no commands of its own.
use std::process::ExitCode;

use e2e_repl::{App, Module};

struct UpdateApp;

impl App for UpdateApp {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_follows(),
            e2e_repl::fava_live(),
            e2e_repl::fava_publications(),
            e2e_repl::fava_primitives(),
        ]
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<UpdateApp>()
}
