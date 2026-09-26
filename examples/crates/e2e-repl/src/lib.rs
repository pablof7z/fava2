//! The command engine every fava2 e2e REPL shares.
//!
//! One line grammar serves a person and a script. An app implements
//! [`Commands`] with one clap `Subcommand` enum, mounts [`KeyCommand`] and
//! [`AccountCommand`], and calls [`run`].

mod account;
mod args;
mod event;
mod input;
mod line;
mod output;
mod run;
mod scope;
mod sent;
mod signed;
mod wait;

pub use account::{AccountCommand, KeyCommand};
pub use args::{PublishArgs, ReadArgs, publish_in};
pub use event::EventCommand;
pub use output::{CommandError, Output, event_output, tags_output};
pub use run::{Commands, CurrentAccount, Session, States, run};
pub use scope::ScopeCommand;
pub use sent::sent_by;
pub use signed::{SignedCommand, signed_event};
pub use wait::wait_until;
