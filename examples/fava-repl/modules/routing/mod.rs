//! `fava_router_app`: `AppRelays`, `fava_router_outbox`: `Outbox`, and `fava_router_fallback`: `Fallback`; and the REPL's
//! `routing` module, which hands out the two routers every session installs empty
//! (`docs/specs/routing.md`, A29). `Fava::router` gives all three (A11).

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

/// `Fava::router::<R>()` for the router types the session installs, `R` named as text:
/// `$fava.router("AppRelays")`. A name that is not one of them is the line's error; the session
/// installs all three, so a bound name never panics.
pub(super) fn router(fava: &Fava, name: &str) -> Result<Value, Failure> {
    match name {
        "AppRelays" => Ok(native!(AppRelays, fava.router::<AppRelays>())),
        "Outbox" => Ok(native!(Outbox, fava.router::<Outbox>())),
        "Fallback" => Ok(native!(Fallback, fava.router::<Fallback>())),
        other => Err(Failure::repl(format!(
            "`{other}` is not an installed router: AppRelays, Outbox or Fallback"
        ))),
    }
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

/// `relays`, `add`, `remove` and `set`, which the three routers have alike.
macro_rules! relay_list_methods {
    ($variant:ident, $list:literal) => {
        [
            Function::sync(
                "relays",
                Some(Receiver::Ref),
                params![],
                "pub fn relays(&self) -> Live<BTreeSet<RelayUrl>>",
                concat!("The ", $list, ", live."),
                |call| {
                    Ok(native!(
                        Live,
                        relay_set_view(this!(call, $variant).relays())
                    ))
                },
            ),
            Function::sync(
                "add",
                Some(Receiver::Ref),
                params![("relay", "RelayUrl")],
                "pub fn add(&self, relay: RelayUrl)",
                concat!("Adds to the ", $list, "; open routes gain what it brings."),
                |call| {
                    this!(call, $variant).add(call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "remove",
                Some(Receiver::Ref),
                params![("relay", "&RelayUrl")],
                "pub fn remove(&self, relay: &RelayUrl)",
                concat!(
                    "Removes from the ",
                    $list,
                    "; open routes keep what they gained (routes only grow), later ones do not get it."
                ),
                |call| {
                    this!(call, $variant).remove(&call.relay_url(0)?);
                    Ok(Value::Null)
                },
            ),
            Function::sync(
                "set",
                Some(Receiver::Ref),
                params![("relays", "impl IntoIterator<Item = RelayUrl>")],
                "pub fn set(&self, relays: impl IntoIterator<Item = RelayUrl>)",
                concat!(
                    "Replaces the ",
                    $list,
                    ": open routes gain the new ones and keep the dropped ones, later routes get exactly this list."
                ),
                |call| {
                    let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
                    this!(call, $variant).set(relays);
                    Ok(Value::Null)
                },
            ),
        ]
    };
}

pub fn fava_router_app() -> Module {
    let mut functions = vec![Function::sync(
        "new",
        None,
        params![("relays", "impl IntoIterator<Item = RelayUrl>")],
        "pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> AppRelays",
        "A router that puts these relays in every read, with all its filters, and every publication.",
        |call| {
            let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
            Ok(native!(AppRelays, AppRelays::new(relays)))
        },
    )];
    functions.extend(relay_list_methods!(AppRelays, "app relays"));
    Module::new("fava_router_app").with_type(TypeBinding::new("AppRelays", functions))
}

pub fn fava_router_outbox() -> Module {
    let mut functions = Vec::from(relay_list_methods!(Outbox, "indexers"));
    functions.extend([
        Function::sync(
            "author_max_write_relays",
            Some(Receiver::Ref),
            params![],
            "pub fn author_max_write_relays(&self) -> Option<usize>",
            "The most write relays of an author a publication goes to, null for every one.",
            |call| {
                Ok(this!(call, Outbox)
                    .author_max_write_relays()
                    .map_or(Value::Null, |max| Value::Number(max.into())))
            },
        ),
        Function::sync(
            "set_author_max_write_relays",
            Some(Receiver::Ref),
            params![("max", "Option<usize>")],
            "pub fn set_author_max_write_relays(&self, max: Option<usize>)",
            "Limits an author's write relays for publications (null: every one). Open publication routes gain relays a larger limit allows; a smaller limit affects later routes.",
            |call| {
                let max = call.convert(0, |value| {
                    convert::optional(value, |value| {
                        convert::unsigned_32(value).map(|max| max as usize)
                    })
                })?;
                this!(call, Outbox).set_author_max_write_relays(max);
                Ok(Value::Null)
            },
        ),
    ]);
    Module::new("fava_router_outbox").with_type(TypeBinding::new("Outbox", functions))
}

pub fn fava_router_fallback() -> Module {
    Module::new("fava_router_fallback").with_type(TypeBinding::new(
        "Fallback",
        Vec::from(relay_list_methods!(Fallback, "fallback relays")),
    ))
}
