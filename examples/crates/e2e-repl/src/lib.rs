//! The command engine every fava2 e2e REPL shares.
//!
//! One line grammar serves a person and a script. An app implements
//! [`Commands`] with one clap `Subcommand` enum, mounts the shared command
//! modules it needs ([`KeyCommand`], [`AccountCommand`], [`EventCommand`],
//! [`RelayCommand`], [`RouterCommand`]) and
//! calls [`run`].
#![doc = include_str!("../README.md")]

mod collect;
mod event;
mod foundation;
mod input;
mod line;
mod object;
mod output;
mod relay;
mod router;
mod run;
mod scope;
mod subscription;
mod wait;

pub use collect::collect_events;
pub use event::{EventCommand, stored_event};
pub use foundation::{
    AccountCommand, KeyCommand, live_author_filters, subscribe_on, wait_for_eose, wait_for_events,
};
pub use object::{Binding, Edit, ObjectId, ObjectRef, Objects, Operand, parse_object};
pub use output::{
    CommandError, Output, event_output, parse_private_key, parse_public_key, tags_output,
};
pub use relay::{RelayCommand, listed_events};
pub use router::{RouterCommand, install_routers};
pub use run::{Commands, Session, States, run};
pub use scope::ScopeCommand;
pub use subscription::{CloseCommand, SubscribeCommand, WaitCommand};
pub use wait::wait_until;
