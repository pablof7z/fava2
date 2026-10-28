//! Turns keys, event ids and events into NIP-19 text, and decodes that text, by calling
//! `fava-nip19`'s own API. It defines no function of its own: it mounts the modules of `fava`,
//! `fava-signer-local`, `fava-event-builder`, `fava-primitives` and `fava-nip19`.
use std::process::ExitCode;

use e2e_repl::{App, Module};

struct Nip19App;

impl App for Nip19App {
    fn modules() -> Vec<Module> {
        vec![
            e2e_repl::fava(),
            e2e_repl::fava_signer_local(),
            e2e_repl::fava_event_builder(),
            e2e_repl::fava_primitives(),
            e2e_repl::fava_nip19(),
        ]
    }
}

fn main() -> ExitCode {
    e2e_repl::run::<Nip19App>()
}
