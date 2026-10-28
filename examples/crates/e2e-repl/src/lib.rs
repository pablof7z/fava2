//! The engine every fava2 e2e REPL shares.
//!
//! An app lists the [`Module`]s it mounts in an [`App`] and calls [`run`]: a session reads like
//! the fava code an app writes, with fava's calls evaluated at a prompt or from a script.
#![doc = include_str!("../README.md")]

mod app;
mod bindings;
mod collect;
mod complete;
mod console;
mod convert;
mod engine;
mod entry;
mod error;
mod module;
mod render;
mod run;
mod screen;
mod syntax;
mod value;
mod wait;
mod widget;

pub use app::{App, run};
pub use bindings::{
    fava, fava_event_builder, fava_follows, fava_live, fava_nip19, fava_primitives,
    fava_publications, fava_relay, fava_relay_pools, fava_router_fallback, fava_router_outbox,
    fava_signer_local,
};
pub use collect::{collect_events, live_author_filters, subscribe_on, wait_for_events};
pub use error::CommandError;
pub use module::{Call, Failure, Function, Module, Param, Receiver, State, TypeBinding};
pub use ratatui;
pub use value::{AppObject, Collected, LiveView, Native, Value};
pub use widget::{Action, Pulse, Row, Widget};
