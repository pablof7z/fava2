//! `fava_router_app`: `AppRouter`, `fava_router_outbox`: `OutboxRouter`, and `fava_router_fallback`: `FallbackRouter`,
//! and the routers a session installs when its settings name them (`docs/specs/routing.md`,
//! A29, A33). `$app_router`, `$outbox_router` and `$fallback_router` are the installed ones;
//! `$fava.router("..")` is `Fava::router` (A11).

use std::collections::BTreeSet;

use fava_live::Live;
use fava_primitives::RelayUrl;
use fava_router_app::AppRouter;
use fava_router_fallback::FallbackRouter;
use fava_router_outbox::OutboxRouter;
use fava_routing::Routers;

use super::{native, params, this};
use crate::convert;
use crate::module::{Failure, Function, Module, Receiver, TypeBinding};
use crate::settings::RouterOptions;
use crate::value::{LiveView, ReplFava, Value};

/// Installs the routers the command line named, always in the order app, outbox, fallback
/// (fallback covers what the earlier ones leave, so it runs last), each with the relays it was
/// given. A session installs its routers once, here; no router named installs none.
pub(super) fn install(fava: ReplFava, options: &RouterOptions) -> ReplFava {
    let mut routers = Routers::new();
    let mut names = Vec::new();
    if let Some(relays) = &options.app {
        routers = routers.with(AppRouter::new(relays.iter().cloned()));
        names.push("AppRouter");
    }
    if let Some(relays) = &options.outbox {
        let outbox = OutboxRouter::new(&fava);
        for relay in relays {
            outbox.add(relay.clone());
        }
        routers = routers.with(outbox);
        names.push("OutboxRouter");
    }
    if let Some(relays) = &options.fallback {
        let fallback = FallbackRouter::new();
        for relay in relays {
            fallback.add(relay.clone());
        }
        routers = routers.with(fallback);
        names.push("FallbackRouter");
    }
    fava.install(routers, names)
        .expect("a new Fava has no routers installed");
    fava
}

/// The handles of the installed routers as the session's first variables: `$app_router`,
/// `$outbox_router` and `$fallback_router`, each only when installed.
pub(super) fn predefined(fava: &ReplFava, options: &RouterOptions) -> Vec<(&'static str, Value)> {
    let mut variables = Vec::new();
    if options.app.is_some() {
        variables.push(("app_router", native!(AppRouter, fava.router::<AppRouter>())));
    }
    if options.outbox.is_some() {
        variables.push((
            "outbox_router",
            native!(OutboxRouter, fava.router::<OutboxRouter>()),
        ));
    }
    if options.fallback.is_some() {
        variables.push((
            "fallback_router",
            native!(FallbackRouter, fava.router::<FallbackRouter>()),
        ));
    }
    variables
}

/// `Fava::router::<R>()` for the router types the session installed, `R` named as text:
/// `$fava.router("AppRouter")`. A name that is not an installed router is the line's error,
/// since `Fava::router` panics for one.
pub(super) fn router(fava: &ReplFava, name: &str) -> Result<Value, Failure> {
    match name {
        "AppRouter" if fava.has_router(name) => Ok(native!(AppRouter, fava.router::<AppRouter>())),
        "OutboxRouter" if fava.has_router(name) => {
            Ok(native!(OutboxRouter, fava.router::<OutboxRouter>()))
        }
        "FallbackRouter" if fava.has_router(name) => {
            Ok(native!(FallbackRouter, fava.router::<FallbackRouter>()))
        }
        other => Err(Failure::repl(format!(
            "`{other}` is not an installed router (install them with `$fava.routing().install($routers)`): AppRouter, OutboxRouter or FallbackRouter"
        ))),
    }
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
        "pub fn new(relays: impl IntoIterator<Item = RelayUrl>) -> AppRouter",
        "A router that puts these relays in every read, with all its filters, and every publication.",
        |call| {
            let relays = call.convert(0, |value| convert::list(value, convert::relay_url))?;
            Ok(native!(AppRouter, AppRouter::new(relays)))
        },
    )];
    functions.extend(relay_list_methods!(AppRouter, "app relays"));
    Module::new("fava_router_app").with_type(TypeBinding::new("AppRouter", functions))
}

pub fn fava_router_outbox() -> Module {
    let mut functions = Vec::from(relay_list_methods!(OutboxRouter, "indexers"));
    functions.extend([
        Function::sync(
            "new",
            None,
            params![("fava", "&Fava")],
            "pub fn new(fava: &Fava) -> OutboxRouter",
            "A router that sends to the write relays of the authors it routes for, learned from their relay lists on its indexers (none yet: `add` gives it some). It reads them through this Fava.",
            |call| {
                let fava = call.convert(0, convert::fava)?;
                Ok(native!(OutboxRouter, OutboxRouter::new(fava)))
            },
        ),
        Function::sync(
            "author_max_write_relays",
            Some(Receiver::Ref),
            params![],
            "pub fn author_max_write_relays(&self) -> Option<usize>",
            "The most write relays of an author a publication goes to, null for every one.",
            |call| {
                Ok(this!(call, OutboxRouter)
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
                this!(call, OutboxRouter).set_author_max_write_relays(max);
                Ok(Value::Null)
            },
        ),
    ]);
    Module::new("fava_router_outbox").with_type(TypeBinding::new("OutboxRouter", functions))
}

pub fn fava_router_fallback() -> Module {
    let mut functions = vec![Function::sync(
        "new",
        None,
        params![],
        "pub fn new() -> FallbackRouter",
        "A router with no relays, which covers what the routers before it leave unrouted (`add` gives it relays).",
        |_| Ok(native!(FallbackRouter, FallbackRouter::new())),
    )];
    functions.extend(relay_list_methods!(FallbackRouter, "fallback relays"));
    Module::new("fava_router_fallback").with_type(TypeBinding::new("FallbackRouter", functions))
}
