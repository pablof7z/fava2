//! `fava_router_app`: `AppRelays`, `fava_router_outbox`: `Outbox`, and `fava_router_fallback`: `Fallback`; and the REPL's
//! `routing` module, which hands out the two routers every session installs empty
//! (`docs/specs/routing.md`, A29).

use std::collections::BTreeSet;

use fava::Fava;
use fava_live::Live;
use fava_primitives::RelayUrl;
use fava_router_app::AppRelays;
use fava_router_fallback::Fallback;
use fava_router_outbox::{Outbox, OutboxConfig};
use fava_routing::Routers;

use super::{native, params, this};
use crate::convert;
use crate::module::{Call, Failure, Function, Module, Receiver, State, TypeBinding};
use crate::value::{LiveView, Value};

/// The routers `install` put in the session's `Fava`.
struct Installed {
    outbox: Outbox,
    fallback: Fallback,
}

/// Routes through `AppRelays` over the session's configured relay list (none by default), then
/// fava-router-outbox and fava-router-fallback, both with no relay; `outbox().add(..)` and
/// `fallback().add(..)` give them relays. A session installs its routers once, here.
pub(super) fn install(fava: Fava, relays: Vec<RelayUrl>, state: &mut State) -> Fava {
    let outbox = Outbox::new(&fava, OutboxConfig::default());
    let fallback = Fallback::new();
    fava.routing().install(
        Routers::new()
            .with(AppRelays::new(relays))
            .with(outbox.clone())
            .with(fallback.clone()),
    );
    state.set(Installed { outbox, fallback });
    fava
}

/// The session's fallback router, for a module function that needs a read with no relay named
/// to reach one.
pub(super) fn fallback(call: &Call) -> Result<Fallback, Failure> {
    Ok(call.state::<Installed>()?.fallback.clone())
}

/// `routing`: the session's routers.
pub(super) fn routing() -> Module {
    Module::new("routing")
        .function(Function::sync(
            "outbox",
            None,
            params![],
            "pub fn outbox() -> Outbox",
            "The outbox router installed in this session, which starts with no indexer.",
            |call| Ok(native!(Outbox, call.state::<Installed>()?.outbox.clone())),
        ))
        .function(Function::sync(
            "fallback",
            None,
            params![],
            "pub fn fallback() -> Fallback",
            "The fallback router installed in this session, which starts with no relay.",
            |call| {
                Ok(native!(
                    Fallback,
                    call.state::<Installed>()?.fallback.clone()
                ))
            },
        ))
}

fn relay_set_view(live: Live<BTreeSet<RelayUrl>>) -> LiveView {
    LiveView::new(live, |relays| {
        Value::List(
            relays
                .iter()
                .map(|relay| Value::Text(relay.to_string()))
                .collect(),
        )
    })
}

pub fn fava_router_app() -> Module {
    Module::new("fava_router_app").with_type(TypeBinding::new(
        "AppRelays",
        vec![Function::sync(
            "new",
            None,
            params![("relays", "impl IntoIterator<Item = RelayUrl>")],
            "pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> AppRelays",
            "A router that puts these relays in every read, with all its filters, and every publication.",
            |call| {
                let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
                Ok(native!(AppRelays, AppRelays::new(relays)))
            },
        )],
    ))
}

pub fn fava_router_outbox() -> Module {
    Module::new("fava_router_outbox").with_type(TypeBinding::new(
        "Outbox",
        vec![
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                "Adds an indexer asked for authors' relay lists; open routes gain what it finds.",
                |call| {
                    this!(call, Outbox).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                "The indexers this router asks.",
                |call| Ok(native!(Live, relay_set_view(this!(call, Outbox).relays()))),
            ),
        ],
    ))
}

pub fn fava_router_fallback() -> Module {
    Module::new("fava_router_fallback").with_type(TypeBinding::new(
        "Fallback",
        vec![
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                "Adds a fallback relay; open routes gain it.",
                |call| {
                    this!(call, Fallback).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                "The relays this router covers authors with.",
                |call| {
                    Ok(native!(
                        Live,
                        relay_set_view(this!(call, Fallback).relays())
                    ))
                },
            ),
        ],
    ))
}
