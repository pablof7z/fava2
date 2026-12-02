//! `fava-repl`: fava's own API, evaluated at a prompt or from a script. A session reads like the
//! fava code an app writes. The engine is in `src/`; the bindings of fava's crates are in
//! `modules/` (a README per directory module shows how an app uses the feature) and the scripts
//! that show fava's behavior in detail are in `showcase/` (`docs/specs/e2e-apps.md`).

mod app;
#[path = "../modules/mod.rs"]
mod bindings;
mod collect;
mod commands;
mod complete;
mod console;
mod convert;
mod engine;
mod entry;
mod error;
mod form;
mod history;
mod module;
mod pane;
mod query;
mod render;
mod run;
mod screen;
mod styled_text;
mod syntax;
mod value;
mod wait;
mod widget;

use std::process::ExitCode;

fn main() -> ExitCode {
    screen::claim_window_resizes();
    app::run::<bindings::Repl>()
}
