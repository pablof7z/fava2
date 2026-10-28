//! Builds, signs, validates and inspects events by calling fava's own API. It defines no function
//! of its own: it mounts the modules of `fava`, `fava-signer-local`, `fava-event-builder` and
//! `fava-primitives`.
use std::process::ExitCode;

use e2e_repl::{App, Module};

struct EventBuilderApp;

impl App for EventBuilderApp {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_accounts(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_primitives(),
        ]
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<EventBuilderApp>()
}
