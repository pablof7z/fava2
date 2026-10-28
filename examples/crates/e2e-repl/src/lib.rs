//! The engine every fava2 e2e REPL shares.
//!
//! An app lists the [`Module`]s it mounts in an [`App`] and calls [`run`]: a session reads like
//! the fava code an app writes, with fava's calls evaluated at a prompt or from a script.
//! Apps not yet converted implement [`Commands`] and call [`run_commands`].
#![doc = include_str!("../README.md")]

mod app;
mod bindings;
mod collect;
mod complete;
mod convert;
mod engine;
mod event;
mod foundation;
mod input;
mod line;
mod module;
mod object;
mod output;
mod render;
mod run;
mod scope;
mod syntax;
mod value;
mod wait;

pub use app::{App, run};
pub use bindings::{
    fava, fava_event_builder, fava_live, fava_primitives, fava_publications, fava_relay,
    fava_relay_pools, fava_router_fallback, fava_router_outbox, fava_signer_local,
};
pub use collect::collect_events;
pub use event::{EventCommand, stored_event};
pub use foundation::{
    AccountCommand, KeyCommand, live_author_filters, subscribe_on, wait_for_events,
};
pub use module::{Call, Failure, Function, Module, Param, Receiver, State, TypeBinding};
pub use object::{Binding, ObjectId, ObjectRef, Objects, parse_object};
pub use output::{
    CommandError, Output, event_output, parse_private_key, parse_public_key, tags_output,
};
pub use run::{Commands, Session, States, run_commands};
pub use scope::ScopeCommand;
pub use value::{AppObject, Collected, LiveView, Native, Value};
pub use wait::wait_until;
