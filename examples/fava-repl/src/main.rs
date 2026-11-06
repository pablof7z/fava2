//! `fava-repl`: fava's own API, evaluated at a prompt or from a script. A session reads like the
//! fava code an app writes. The engine is in `src/`; the bindings of fava's crates and the
//! showcases that tell what an app does with them are in `modules/` (`docs/specs/e2e-apps.md`).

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
mod module;
mod query;
mod render;
mod run;
mod screen;
mod syntax;
mod value;
mod wait;
mod widget;

use std::process::ExitCode;

fn main() -> ExitCode {
    screen::claim_window_resizes();
    app::run::<bindings::Repl>()
}
