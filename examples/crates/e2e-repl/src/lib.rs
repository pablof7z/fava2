//! The command engine every fava2 e2e REPL shares.
//!
//! One line grammar serves a person and a script. An app implements
//! [`Commands`] with one clap `Subcommand` enum, mounts [`KeyCommand`] and
//! [`AccountCommand`], and calls [`run`].
#![doc = include_str!("../README.md")]

mod collect;
mod foundation;
mod input;
mod line;
mod output;
mod run;
mod wait;

pub use collect::collect_events;
pub use foundation::{
    AccountCommand, KeyCommand, ScopeCommand, live_author_filters, subscribe_on, wait_for_eose,
    wait_for_events,
};
pub use output::{
    CommandError, Output, event_output, parse_private_key, parse_public_key, tags_output,
};
pub use run::{Commands, Session, States, run};
pub use wait::wait_until;
